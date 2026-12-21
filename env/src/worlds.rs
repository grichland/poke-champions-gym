//! `lookahead`'s worlds (`worlds` 2 or more): guesses of the opponent's hidden information, each a
//! possible completion of their three with one guessed build per Pokemon whose build is not given.
//!
//! - Completions: the Pokemon that have entered (the lead first, then the others shown) plus a
//!   choice among the unseen preview members (10 choices once only the lead is out, 4 after a
//!   second has entered, 1 after the third); unseen members take the State's team slots in
//!   ascending preview index.
//! - Weight of a completion: the product over the unseen preview members of rate(species) for those
//!   in it and 1 - rate for those left out, normalised (`Rates`, from a `brings` file; 0.5 for a
//!   species it lacks; all equal without a file).
//! - Worlds: max(`worlds`, completions); one per completion first, the rest shared by weight
//!   (largest remainder) among the completions with a build to draw. A world weighs its
//!   completion's weight over its completion's number of worlds.
//! - Builds: a pure function of the Battle and a per-battle key (`Battle::key` mixed with the
//!   player's seed), so nothing is kept between decisions. Stratified over the worlds (`Strata`):
//!   per preview index whose build is not given, the worlds holding it are laid one after another
//!   on [0, 1), each over a length its weight's share, in an order of their own (a permutation from
//!   the key and the preview index), and each gets the middle of its length, all moved by one
//!   offset from the key; the table's candidates are laid on [0, 1) by count, grouped by item
//!   (items by summed count). A world takes the candidate under its point; while that one is
//!   excluded (by `excluded`, the speed facts, Item Clause against an item another of theirs is
//!   known to hold or to have had, or against one drawn before in this world, in ascending preview
//!   index), the point's place inside that candidate's interval is read on [0, 1) again. When Item
//!   Clause would leave nothing, the candidates are drawn as they are and the one drawn has its
//!   item replaced by the fill's next choice (`complete::rehome`, `Member::replaced`; its speed
//!   repair made again, or its speed facts dropped; `Checks::clause`; an item another member of the
//!   world showed counts as drawn while items cannot have changed hands; with the option off the
//!   rule is dropped). Mega Stones are not limited in the draws: the engine lets one Mega Evolve
//!   per side (`State::mega_spent`, set from the Battle); after the draws `theirmega` may weight
//!   the worlds by their stone holders (below). So a candidate's share of the worlds' weight is its
//!   count share among those that pass, within about one world's weight, and a world's build
//!   changes only when a candidate on its way is excluded (drawing each world on its own instead, a
//!   build's share could be far from its count with a few worlds). When no build of the table
//!   agrees with the reveals and `Checks::movefix` is on, the candidates are those that agree by
//!   function with the revealed moves put in (`complete::match_moves`, at the table build's count;
//!   `Member::movefix`, the id gains `-m`), the table's builds counted as passed over first. A
//!   Pokemon with no candidate left gets the fill's complete build (`complete::fill_build`, Item
//!   Clause in the same order); a build short of something is topped up by it (`Member::topped`).
//!   `item_shares` compares the worlds' item shares with the table's (the search notes).
//! - Mega Stone holders (`Checks::theirmega` W): once a world's builds are drawn its holders are
//!   counted (`World::holders`, `stone_holder`: a member that Mega Evolved, or whose item shown,
//!   else whose build, is a Mega Stone of its species, as `lookahead`'s `onemega` tests ours). With
//!   W below 1 (the default 0.3, `THEIRMEGA_DEFAULT`) a world whose three does not hold exactly one
//!   has its weight multiplied by W, then every world's weight by one factor so that their sum is
//!   unchanged (`one_mega`; `World::theirmega`); when no world, or every world, holds exactly one,
//!   nothing changes. W = 0: those worlds are left out (unless none would be left). A weight, not a
//!   mask: in recorded Reg M-D ladder battles 15% of the threes brought held no holder and 5% held
//!   two. The draws are made first (a world's holders are known only once drawn), so below 1 the
//!   worlds' item shares no longer follow the table's counts for the species that hold a stone in
//!   some builds (`item_shares` shows it), and the effective bring rates no longer follow `brings`
//!   (a six's only holder is brought more often than its rate). The factor acts on the builds
//!   drawn, not on a three's chance of holding exactly one: when a stone build is rare the few
//!   worlds that drew it take the weight (with W = 0 possibly all of it), and each call (each of
//!   team preview's `previewdraws`) decides alone. A world weighted down costs the search as much
//!   as any other. W = 1: off, the worlds unweighted. `lookahead`'s single world (`worlds` 1) is
//!   not weighted.
//! - A world's id: completion (its three preview indices, ascending), draw number and redraw count
//!   (the candidates its draws passed over, excluded now, over its three), as `c013-d0-r2`.
//! - Evidence (`Checks`): the facts the Battle recorded about a Pokemon without a reveal
//!   (`battle::facts`) exclude builds too, each kind only when its check is on. When no candidate
//!   that passes the reveals passes every fact, the fewest facts that leave one candidate passing
//!   all the others are dropped (ties: the lowest fact bits; `usable_facts`); the item-effect facts
//!   (`ITEM_FACTS`: Leftovers, Life Orb, Rocky Helmet, Sitrus Berry, Focus Sash) are never dropped:
//!   when no candidate passes them the build drawn has its item replaced instead (`item_rehome`,
//!   `complete::rehome`). `Member::dropped` names the facts dropped.
//! - Speed (`Checks::speed`, `battle::speed`, `speedfix`): a build whose speed interval contradicts
//!   a turn's order is excluded. When every candidate passing the other checks fails it: with
//!   `speedfix`, each world draws among the candidates that pass the other checks (and Item Clause,
//!   then without) and can be repaired, with the nearest nature and Speed points that fit every
//!   speed fact (`Member::repaired`; the id gains `-s`); else, or when none can be repaired, the
//!   speed facts are dropped (`Member::speed_dropped`).
//!
//! - One-sided speed facts (`Checks::speed_one`, `battle::speed`): their plain move first and
//!   ours stopped before acting (fainted, flinched, could not move) count with the speed facts.
//! - Scarf fallback (`Checks::scarf`): when no candidate passing the other checks can be repaired
//!   by nature and points, those whose item was not shown, holding four damaging moves, of a
//!   species the table shows with a Choice item, and with no Choice Scarf known on another of
//!   theirs (Item Clause) are given a Choice Scarf and repaired again (`speedfix::scarf_repair`;
//!   `Member::repaired` names the item); only then are the speed facts dropped. `Checks::speedhp`:
//!   the points a repair frees go to HP.
//! - Damage (`Checks::damage`, `battle::facts_damage`, `damage`): per candidate (as repaired), the
//!   damage facts it cannot explain; soft (default) each multiplies its count in the draws by
//!   `damage::SOFT` (`Strata`); `Checks::damage_hard` excludes it (`Exclusion::Damage`). When no
//!   candidate passing the other checks explains them all, `damage_hard` excludes nothing and the
//!   facts are named dropped (soft: the factors still count the facts each fails).
//!   `Checks::likelihood` (off by default): soft, each fact weighs a build by the share of the 16
//!   rolls that give the hit, at least `damage::SOFT` (`damage::likelihood`).
//! - Archetypes (`Checks::archetype`, off by default): within an item the strata order the builds
//!   by the attacking class of their moves (none, physical, special, both), then by move set, each
//!   group by its summed count, then the spreads by count (`Strata::new`), so that evenly spaced
//!   points reach the move sets before the spreads; a candidate's expected share of the worlds is
//!   its count share either way.
//! - Coverage draws (`Checks::cover` T, off by default): per preview index the strata are laid by a
//!   proposal flatter than the counts (`cover_ratios`: item shares and, within an item, build
//!   counts raised to T; with `coverfloor` F an item of count share F or more gets at least one
//!   world's share), and each world's weight is multiplied by its drawn builds' count share over
//!   proposal share (importance weights), then all scaled back to their former sum. More distinct
//!   builds are drawn; a world weighted down costs the search as much as any other.
//! - Their choices (`Checks::choices` T, off by default): each world's weight times, per member
//!   drawn from the table, `damage::choice_likelihood` (a softmax with `choicebeta` over its
//!   build's moves' damage at each recorded hit of theirs: a build whose other moves would have
//!   done much more than the one they chose explains the choice less) at least `CHOICE_FLOOR`, to
//!   the power T, then all scaled back to their former sum. A stand-in for an opponent policy.
//! - `worlds_scaled`: the same with a factor on each candidate's count in the draws (the accuracy
//!   audit's trained predictor); `worlds` is it with none.
//!
//! To add a check: record its fact in `battle::facts` (a bit, the events that set it, where it
//! stays silent), give it an `Exclusion` kind and a `Checks` switch here, test it in
//! `fact_excludes`, and add its option in `lookahead::Config::check` (`battle::facts` header: the
//! five steps); tests go in `battle/tests/facts.rs` and `env/tests/evidence.rs`, the gate is
//! `bench`'s `evidence_gate`.

use crate::complete::{fill_build, match_moves, problems, rehome, revealed_moves, BuildKind, Ctx};
use crate::from_battle::{items_may_move, mega_form_ability, OppGuess};
use crate::sets::{BuildTable, Cand};
use crate::speedfix::{repair_with, repaired, scarf_repair, speed_excluded, speed_fails, tie_factor, Repair};
use battle::speed::SpeedFact;
use crate::teams::mix;
use battle::facts::{Shows, ENTRY, ENTRY_MASK, F_CHOICE_LOCK};
use battle::facts_items::{F_LEFTOVERS, F_LIFE_ORB, F_LIFE_ORB_SF, F_ROCKY_HELMET, F_SASH, F_SITRUS};
use battle::{Battle, ItemState, MonState};
use cg_engine::sim::data::*;
use cg_engine::sim::MonSpec;
use std::sync::{Arc, Mutex, OnceLock};

/// Why a candidate build is not used: a reveal it contradicts, or Item Clause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// a move it used that the build lacks
    Move,
    /// the item shown or lost differs
    Item,
    /// it Mega Evolved and the build does not hold that Mega Stone
    MegaStone,
    /// the ability shown differs
    Ability,
    /// two different moves chosen in one stay, and the build holds a Choice item (without Klutz) or
    /// has Gorilla Tactics
    ChoiceLock,
    /// it entered without the row the build's ability or item writes on entry
    Entry,
    /// below full HP at the end of a turn without a Leftovers row, and the build holds Leftovers
    Leftovers,
    /// its damaging move hit without a Life Orb row, and the build holds Life Orb
    LifeOrb,
    /// our contact move hit it without a Rocky Helmet row, and the build holds Rocky Helmet
    RockyHelmet,
    /// on the field at half HP or less without eating a Sitrus Berry, and the build holds one
    SitrusBerry,
    /// our move's first hit took it from full HP to 0 without a Focus Sash row, and the build holds
    /// one
    FocusSash,
    /// a turn's order: it moved first while surely slower, or second while surely faster
    /// (`battle::speed`)
    Speed,
    /// a hit it dealt or took that its build cannot explain (`damage`; excluded only with
    /// `damage_hard`, else down-weighted)
    Damage,
    /// another of theirs holds the item or had it (shown, used up or lost), or a build drawn before
    /// in the world does (evidence kinds go before this one)
    ItemClause,
}

/// The kinds of `Exclusion` in order, by the names the search notes use.
pub const EXCLUSIONS: [(Exclusion, &str); N_EXCLUSIONS] = [
    (Exclusion::Move, "move"),
    (Exclusion::Item, "item"),
    (Exclusion::MegaStone, "mega_stone"),
    (Exclusion::Ability, "ability"),
    (Exclusion::ChoiceLock, "choice_lock"),
    (Exclusion::Entry, "entry"),
    (Exclusion::Leftovers, "leftovers"),
    (Exclusion::LifeOrb, "life_orb"),
    (Exclusion::RockyHelmet, "rocky_helmet"),
    (Exclusion::SitrusBerry, "sitrus_berry"),
    (Exclusion::FocusSash, "focus_sash"),
    (Exclusion::Speed, "speed"),
    (Exclusion::Damage, "damage"),
    (Exclusion::ItemClause, "item_clause"),
];

/// The number of `Exclusion` kinds.
pub const N_EXCLUSIONS: usize = 14;

/// The default of `Checks::theirmega` (`lookahead` option `theirmega`): 0.3, fitted on 121 recorded
/// Reg M-D battles with all three of theirs seen (see `lookahead`'s module documentation). 1 is
/// off: the worlds unweighted. Changing it changes `NONE` and `ALL` (`checks` leaves the option)
/// but not `DEV12` and `DEV10` (which keep 1); the tests that rebuild those older defaults from
/// option strings (`DEV13_OFF` in env/tests/scorer_budget.rs and the like) carry `theirmega=1`.
pub const THEIRMEGA_DEFAULT: f64 = 0.3;

/// The evidence checks in use (`lookahead` options `checks`, `choice_lock`, `entry`, `leftovers`,
/// `life_orb`, `rocky_helmet`, `berry`, `sash`, `speed`, `speedfix`), and the item rule `clause`,
/// the repair `movefix` and the weight `theirmega`, which `checks` does not touch. `Default` is the
/// kinds that deleted the true build zero times in the gate (bench `evidence_gate`), the rules on,
/// and `theirmega` at `THEIRMEGA_DEFAULT`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checks {
    /// two different moves in one stay: no Choice item
    pub choice_lock: bool,
    /// no entry announcement: not that ability or item
    pub entry: bool,
    /// no Leftovers heal where the engine writes one
    pub leftovers: bool,
    /// no Life Orb recoil where the engine writes one
    pub life_orb: bool,
    /// no Rocky Helmet damage where the engine writes one
    pub rocky_helmet: bool,
    /// no Sitrus Berry eaten at half HP or less (`battle::facts_items::F_SITRUS`)
    pub berry: bool,
    /// no Focus Sash row on a one-hit KO from full HP (`battle::facts_items::F_SASH`)
    pub sash: bool,
    /// turn order against speed
    pub speed: bool,
    /// the speed repair (`speedfix`), with `speed`
    pub speedfix: bool,
    /// no build agrees with the revealed moves: the builds that agree by function
    /// (`complete::match_moves`, option `movefix`); not an evidence check: `NONE` and `ALL` both
    /// keep it on, `checks=0` leaves it
    pub movefix: bool,
    /// Item Clause without exception, in every world: no member holds an item another of theirs
    /// holds or had (shown, used up or lost) while items cannot have changed hands (passed over
    /// before the draw under `hard_clause`; with an Illusion possible, the holder's build holds it
    /// in the world, which counts it as drawn), nor one a teammate drew in its world (always); when
    /// every build left holds one, its item is replaced (`complete::rehome`). Off: the rule is
    /// dropped when it leaves nothing. A rule, not evidence: `checks` leaves it
    pub clause: bool,
    /// the one-sided turn-order facts (`battle::speed`, ours stopped before acting), with `speed`
    pub speed_one: bool,
    /// the Scarf fallback of the speed repair (`speedfix::scarf_repair`), with `speedfix`
    pub scarf: bool,
    /// the points a speed repair frees go to HP (`speedfix::repair_with`), with `speedfix`
    pub speedhp: bool,
    /// the damage facts (`damage`, `battle::facts_damage`): a build that cannot explain a hit is
    /// down-weighted
    pub damage: bool,
    /// with `damage`: excluded instead (a mode, not a check: `checks` leaves it)
    pub damage_hard: bool,
    /// the factor on the weight of a world whose three does not hold exactly one Mega Stone holder,
    /// 0..=1 (`one_mega`; 1 off; a rule, not evidence: `checks` leaves it)
    pub theirmega: f64,
    /// the strata grouped by archetype within an item (`Strata::new`; option `archetype`, default
    /// off): the item's builds by attacking class of their moves, then by move set, then spread by
    /// count, so that the worlds' points cover the move sets before the spreads
    pub archetype: bool,
    /// with `damage` (soft): a build's count in the draws times, per damage fact, the share of the
    /// 16 rolls that give the hit, at least `damage::SOFT` (`damage::likelihood`; option
    /// `likelihood`, default off), instead of `SOFT` per fact failed and 1 per fact met
    pub likelihood: bool,
    /// coverage draws (`cover`; 0: off): per preview index the draws follow a proposal flatter than
    /// the counts, the items' shares and each item's builds' shares raised to this power (0 < T <=
    /// 1), and every item with a count share of at least `coverfloor` given at least one world's
    /// share; each world's weight is then multiplied by its builds' count share over proposal share
    /// (importance weights), all then scaled back to their former sum (`cover_ratios`)
    pub cover: f64,
    /// with `cover`: the count share above which an item is given at least one world's share (0:
    /// none)
    pub coverfloor: f64,
    /// their choices as evidence (`choices` T; 0: off): each world's weight times, per member drawn
    /// from the table, `damage::choice_likelihood` (at least `CHOICE_FLOOR`) to the power T, all
    /// then scaled back to their former sum
    pub choices: f64,
    /// with `choices`: the softmax's sharpness over the damage shares (`damage::choice_likelihood`)
    pub choicebeta: f64,
}

/// The least `damage::choice_likelihood` counts at (`Checks::choices`).
pub const CHOICE_FLOOR: f64 = 0.05;

/// The default of `Checks::choicebeta`.
pub const CHOICEBETA_DEFAULT: f64 = 8.0;

impl Checks {
    /// `checks=0`: no evidence check; the rules (`movefix`, `clause`) stay on.
    pub const NONE: Checks = Checks {
        choice_lock: false,
        entry: false,
        leftovers: false,
        life_orb: false,
        rocky_helmet: false,
        berry: false,
        sash: false,
        speed: false,
        speedfix: false,
        movefix: true,
        clause: true,
        speed_one: false,
        scarf: false,
        speedhp: false,
        damage: false,
        damage_hard: false,
        theirmega: THEIRMEGA_DEFAULT,
        archetype: false,
        likelihood: false,
        cover: 0.0,
        coverfloor: 0.0,
        choices: 0.0,
        choicebeta: CHOICEBETA_DEFAULT,
    };
    /// `checks=1`: every evidence check but `damage_hard` and the off-by-default options; the rules
    /// on.
    pub const ALL: Checks = Checks {
        choice_lock: true,
        entry: true,
        leftovers: true,
        life_orb: true,
        rocky_helmet: true,
        berry: true,
        sash: true,
        speed: true,
        speedfix: true,
        movefix: true,
        clause: true,
        speed_one: true,
        scarf: true,
        speedhp: true,
        damage: true,
        damage_hard: false,
        theirmega: THEIRMEGA_DEFAULT,
        archetype: false,
        likelihood: false,
        cover: 0.0,
        coverfloor: 0.0,
        choices: 0.0,
        choicebeta: CHOICEBETA_DEFAULT,
    };
    /// An older default, kept so that tests can reproduce it: `ALL` without the one-sided speed
    /// facts, the Scarf fallback, `speedhp` and the damage facts
    /// (`speed_one=0,scarf=0,speedhp=0,damage=0`), and with `theirmega` off (`theirmega=1`).
    pub const DEV12: Checks = Checks { speed_one: false, scarf: false, speedhp: false, damage: false, theirmega: 1.0, ..Checks::ALL };
    /// An older default, kept so that tests can reproduce it: `DEV12` without the Sitrus Berry and
    /// Focus Sash checks and Item Clause (`berry=0,sash=0,clause=0`).
    pub const DEV10: Checks = Checks { berry: false, sash: false, clause: false, ..Checks::DEV12 };
    /// The fact bits these checks read.
    pub fn mask(self) -> u32 {
        (if self.choice_lock { F_CHOICE_LOCK } else { 0 })
            | (if self.entry { ENTRY_MASK } else { 0 })
            | (if self.leftovers { F_LEFTOVERS } else { 0 })
            | (if self.life_orb { F_LIFE_ORB | F_LIFE_ORB_SF } else { 0 })
            | (if self.rocky_helmet { F_ROCKY_HELMET } else { 0 })
            | (if self.berry { F_SITRUS } else { 0 })
            | (if self.sash { F_SASH } else { 0 })
    }
}

impl Default for Checks {
    fn default() -> Self {
        Checks::ALL
    }
}

/// Whether fact bit `bit` excludes build `c` by the engine's rules (a build whose ability or item
/// explains the observation passes): the Choice fact a Choice item without Klutz, or Gorilla
/// Tactics; an entry fact the build's ability when its species has it outside a Mega form, or the
/// build's item without Klutz (unless items may have changed hands, `free`).
pub fn fact_excludes(bit: usize, c: &MonSpec, free: bool) -> bool {
    let klutz = c.ability == abilities::KLUTZ;
    if bit == 0 {
        return (c.item.data().is_choice && !klutz) || c.ability == abilities::GORILLATACTICS;
    }
    if let Some(x) = item_fact_excludes(1 << bit, c, free) {
        return x;
    }
    match ENTRY.get(bit - 1).map(|x| x.shows) {
        Some(Shows::Ability(a)) => c.ability == a && c.species.data().abilities.contains(&a),
        Some(Shows::Item(i)) => !free && c.item == i && !klutz,
        None => false,
    }
}

/// The item-effect facts (`battle::facts_items`), None for another bit: the build holds the item,
/// without Klutz (Magic Room, Embargo-like effects and ability changes are left out when
/// recording), unless items may have changed hands (`free`); Life Orb also passes with Magic Guard,
/// and after a move with secondary effects with Sheer Force (engine `moves.rs`
/// `suppressing_secondaries`).
fn item_fact_excludes(fact: u32, c: &MonSpec, free: bool) -> Option<bool> {
    let held = |i: ItemId| !free && c.item == i && c.ability != abilities::KLUTZ;
    Some(match fact {
        F_LEFTOVERS => held(items::LEFTOVERS),
        F_LIFE_ORB => held(items::LIFEORB) && c.ability != abilities::MAGICGUARD,
        F_LIFE_ORB_SF => held(items::LIFEORB) && c.ability != abilities::MAGICGUARD && c.ability != abilities::SHEERFORCE,
        F_ROCKY_HELMET => held(items::ROCKYHELMET),
        F_SITRUS => held(items::SITRUSBERRY),
        F_SASH => held(items::FOCUSSASH),
        _ => return None,
    })
}

/// The first evidence fact in `facts` that build `c` cannot explain, as its kind.
pub fn evidence(facts: u32, c: &MonSpec, free: bool) -> Option<Exclusion> {
    let mut f = facts;
    while f != 0 {
        let bit = f.trailing_zeros() as usize;
        f &= f - 1;
        if fact_excludes(bit, c, free) {
            return Some(match 1u32 << bit {
                F_CHOICE_LOCK => Exclusion::ChoiceLock,
                F_LEFTOVERS => Exclusion::Leftovers,
                F_LIFE_ORB | F_LIFE_ORB_SF => Exclusion::LifeOrb,
                F_ROCKY_HELMET => Exclusion::RockyHelmet,
                F_SITRUS => Exclusion::SitrusBerry,
                F_SASH => Exclusion::FocusSash,
                _ => Exclusion::Entry,
            });
        }
    }
    None
}

/// The evidence facts of `facts` build `c` cannot explain, as bits.
pub fn failed_facts(facts: u32, c: &MonSpec, free: bool) -> u32 {
    let mut f = facts;
    let mut out = 0;
    while f != 0 {
        let bit = f.trailing_zeros() as usize;
        f &= f - 1;
        if fact_excludes(bit, c, free) {
            out |= 1 << bit;
        }
    }
    out
}

/// The item-effect facts (`battle::facts_items::MASK`: Leftovers, Life Orb, Rocky Helmet, Sitrus
/// Berry, Focus Sash): never dropped. When no candidate passes them, the build drawn keeps all else
/// and its item is replaced (`complete::rehome`, as for Item Clause; `item_rehome`).
pub const ITEM_FACTS: u32 = battle::facts_items::MASK;

/// The facts of `facts` used for a Pokemon whose candidates are `cands`: all of them, unless no
/// candidate that passes the reveals passes them all; then the fewest facts other than the
/// item-effect ones (`ITEM_FACTS`) that leave one candidate passing every other fact but those,
/// ties by the lowest bits (dropping facts in bit order until one passes would drop unrelated ones
/// first). Returns (used, dropped); the item-effect facts are always used.
pub fn usable_facts(m: &MonState, facts: u32, cands: &[Cand], free: bool) -> (u32, u32) {
    if facts == 0 {
        return (0, 0);
    }
    let open: Vec<&MonSpec> = cands.iter().map(|c| &c.spec).filter(|c| excluded(m, 0, c, free).is_none()).collect();
    if open.is_empty() || open.iter().any(|c| evidence(facts, c, free).is_none()) {
        return (facts, 0);
    }
    let rest = facts & !ITEM_FACTS;
    let need = open.iter().map(|c| failed_facts(rest, c, free)).min_by_key(|x| (x.count_ones(), *x)).unwrap_or(0);
    (facts & !need, need)
}

/// The item-effect facts of `used` (`usable_facts`) to be met by replacing the drawn build's item
/// rather than by excluding builds: all of them when no candidate passing the reveals and the other
/// facts passes them, else none.
pub fn item_rehome(m: &MonState, used: u32, cands: &[Cand], free: bool) -> u32 {
    let items = used & ITEM_FACTS;
    if items == 0 {
        return 0;
    }
    let open: Vec<&MonSpec> = cands.iter().map(|c| &c.spec).filter(|c| excluded(m, used & !ITEM_FACTS, c, free).is_none()).collect();
    if open.is_empty() || open.iter().any(|c| evidence(items, c, free).is_none()) {
        0
    } else {
        items
    }
}

/// The first reveal of opposing Pokemon `m` that build `c` contradicts, then the first evidence
/// fact of `facts` (`battle::facts` bits, those in use) it cannot explain, or None when it passes:
/// every move it used, its Mega Stone when it Mega Evolved, the item shown or lost (unless items
/// may have changed hands, `free`), the ability shown (not a Mega form's own). Every check of a
/// build is made here.
pub fn excluded(m: &MonState, facts: u32, c: &MonSpec, free: bool) -> Option<Exclusion> {
    let mv = &c.moves[..(c.nmoves as usize).min(4)];
    if m.moves.iter().flatten().any(|x| *x != moves::STRUGGLE && !mv.contains(x)) {
        return Some(Exclusion::Move);
    }
    if let Some(stone) = m.form.filter(|f| f.data().is_mega).and_then(|f| f.data().mega_stone) {
        if c.item != stone {
            return Some(Exclusion::MegaStone);
        }
    }
    let shown_item = match m.item {
        ItemState::Held(i) | ItemState::Gone(Some(i)) => Some(i),
        _ => None,
    };
    if !free && shown_item.map_or(false, |i| i != c.item) {
        return Some(Exclusion::Item);
    }
    let shown_ab = m.base_ability.or(m.ability).filter(|a| !mega_form_ability(m, *a));
    if shown_ab.map_or(false, |a| a != c.ability) {
        return Some(Exclusion::Ability);
    }
    evidence(facts, c, free)
}

/// `excluded`, then the speed facts `sp` (`battle::speed`, those in use): `Exclusion::Speed` when
/// the build's speed contradicts a turn's order.
pub fn excluded_with(m: &MonState, facts: u32, sp: &[SpeedFact], c: &MonSpec, free: bool) -> Option<Exclusion> {
    excluded(m, facts, c, free).or_else(|| speed_excluded(sp, c, free).map(|_| Exclusion::Speed))
}

/// The speed facts of preview index `i` that `checks` read (none while items may have changed
/// hands).
pub fn speed_facts(b: &Battle, i: usize, checks: Checks, free: bool) -> Vec<SpeedFact> {
    if checks.speed && !free {
        b.speed.of_with(i, checks.speed_one).copied().collect()
    } else {
        Vec::new()
    }
}

/// Whether the Scarf fallback may give candidate `c` of opposing Pokemon `m` (preview index `i`) a
/// Choice Scarf: its item not shown (nor a Mega Stone it evolved with), four damaging moves, no
/// Choice Scarf known on another of theirs (Item Clause), a species the table shows with a Choice
/// item (`cands`), no Choice lock fact recorded (two different moves in one stay: no Choice item,
/// whether that check is on or not), and the build with the Scarf passing every reveal and evidence
/// fact in use (`facts`).
pub fn scarf_allowed(b: &Battle, i: usize, m: &MonState, cands: &[Cand], c: &MonSpec, facts: u32) -> bool {
    if b.facts.mons[i] & F_CHOICE_LOCK != 0 || excluded(m, facts, &MonSpec { item: items::CHOICESCARF, ..*c }, false).is_some() {
        return false;
    }
    let known = m.item != ItemState::Unknown || m.form.map_or(false, |f| f.data().is_mega);
    let moves = &c.moves[..(c.nmoves as usize).min(4)];
    let damaging = moves.len() >= 4 && moves.iter().all(|x| x.data().category != Category::Status);
    let choice_user = cands.iter().any(|x| x.spec.item.data().is_choice);
    !known && damaging && choice_user && c.ability != abilities::KLUTZ && !known_items(b, i as u8).contains(&items::CHOICESCARF)
}

/// How the speed facts of one opposing Pokemon are used in its draws.
#[derive(Clone, Debug, Default)]
pub struct SpeedUse {
    /// tested per candidate
    pub facts: Vec<SpeedFact>,
    /// no candidate passing the other checks passes them: per candidate index, its repair
    /// (`speedfix`)
    pub repairs: Option<Vec<Option<Repair>>>,
    /// facts dropped: no candidate passing the other checks passes or can be repaired
    pub dropped: u8,
}

/// The speed facts of preview index `i` and their use for candidates `cands` (`facts`: the evidence
/// bits in use): tested when one candidate passing the other checks passes them (neither
/// contradicted nor tie-struck: `speedfix::speed_fails`); else repaired (`speedfix`) when one such
/// candidate can be; else dropped.
pub fn speed_use(b: &Battle, i: usize, cands: &[Cand], facts: u32, checks: Checks, free: bool) -> SpeedUse {
    let sp = speed_facts(b, i, checks, free);
    let m = &b.sides[1].team[i];
    let open = |c: &Cand| excluded(m, facts, &c.spec, free).is_none();
    if sp.is_empty() || !cands.iter().any(open) || cands.iter().any(|c| open(c) && !speed_fails(&sp, &c.spec, free)) {
        return SpeedUse { facts: sp, ..SpeedUse::default() };
    }
    if checks.speedfix {
        let repairs: Vec<Option<Repair>> = cands.iter().map(|c| if open(c) { repair_with(&c.spec, &sp, checks.speedhp) } else { None }).collect();
        if repairs.iter().any(|r| r.is_some()) {
            return SpeedUse { facts: sp, repairs: Some(repairs), dropped: 0 };
        }
        // no nature and points fit: a Choice Scarf where one may be held
        if checks.scarf {
            let repairs: Vec<Option<Repair>> = cands.iter().map(|c| if open(c) && scarf_allowed(b, i, m, cands, &c.spec, facts) { scarf_repair(&c.spec, &sp, checks.speedhp) } else { None }).collect();
            if repairs.iter().any(|r| r.is_some()) {
                return SpeedUse { facts: sp, repairs: Some(repairs), dropped: 0 };
            }
        }
    }
    SpeedUse { facts: Vec::new(), repairs: None, dropped: sp.len() as u8 }
}

/// Per species, the rate at which it is brought when shown at preview (a `brings` file).
#[derive(Clone, Debug, Default)]
pub struct Rates {
    /// per species id, its bring rate (None: not in the file)
    pub by: Vec<Option<f64>>,
}

impl Rates {
    /// A JSON object of species id (or name) to a rate between 0 and 1.
    pub fn from_json(text: &str) -> Result<Rates, String> {
        use crate::teams::Json;
        let Json::Obj(fields) = Json::parse(text)? else { return Err("brings: need an object of species and rates".into()) };
        let mut by = vec![None; SPECIES.len()];
        for (name, v) in &fields {
            let id: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
            let sp = SpeciesId::from_id(&id).ok_or_else(|| format!("brings: unknown species {:?}", name))?;
            let r = v.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| format!("brings: {}: need a rate between 0 and 1", name))?;
            by[sp.0 as usize] = Some(r);
        }
        Ok(Rates { by })
    }
    /// The species' rate; 0.5 when the file lacks it.
    pub fn rate(&self, sp: SpeciesId) -> f64 {
        self.by.get(sp.0 as usize).copied().flatten().unwrap_or(0.5)
    }
}

/// A brings file's rates, read once per path.
pub fn rates_file(path: &str) -> Result<Arc<Rates>, String> {
    static C: OnceLock<Mutex<Vec<(String, Arc<Rates>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, r)) = c.iter().find(|(k, _)| k == path) {
        return Ok(r.clone());
    }
    let text = crate::teams::read_file(path)?;
    let r = Arc::new(Rates::from_json(&text).map_err(|e| format!("{}: {}", path, e))?);
    c.push((path.to_string(), r.clone()));
    Ok(r)
}

/// Per species, how often each item was seen on it: over every sighting (`all`, the leads included)
/// and over those where it led (`lead`): a `leads` file.
#[derive(Clone, Debug, Default)]
pub struct Leads {
    by: Vec<Option<LeadItems>>,
}

#[derive(Clone, Debug, Default)]
struct LeadItems {
    all: Vec<(ItemId, f64)>,
    lead: Vec<(ItemId, f64)>,
}

/// `Leads::factor`'s prior: sightings' worth of "as often as overall" in an item's rate among
/// leads; and the factor's bounds.
const LEADS_PRIOR: f64 = 3.0;
const LEADS_BOUNDS: (f64, f64) = (0.25, 4.0);

impl Leads {
    /// A JSON object of species id (or name) to `{"all": {item: count}, "lead": {item: count}}`.
    pub fn from_json(text: &str) -> Result<Leads, String> {
        use crate::teams::Json;
        let plain = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let Json::Obj(fields) = Json::parse(text)? else { return Err("leads: need an object of species".into()) };
        let mut by: Vec<Option<LeadItems>> = vec![None; SPECIES.len()];
        for (name, v) in &fields {
            let sp = SpeciesId::from_id(&plain(name)).ok_or_else(|| format!("leads: unknown species {:?}", name))?;
            let counts = |key: &str| -> Result<Vec<(ItemId, f64)>, String> {
                let Some(Json::Obj(items)) = v.get(key) else { return Err(format!("leads: {}: need an object {:?} of items and counts", name, key)) };
                items
                    .iter()
                    .map(|(it, n)| {
                        let id = ItemId::from_id(&plain(it)).ok_or_else(|| format!("leads: {}: unknown item {:?}", name, it))?;
                        let n = n.as_f64().filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| format!("leads: {}: {}: need a count of 0 or more", name, it))?;
                        Ok((id, n))
                    })
                    .collect()
            };
            by[sp.0 as usize] = Some(LeadItems { all: counts("all")?, lead: counts("lead")? });
        }
        Ok(Leads { by })
    }

    /// The factor on the weight of a build of `sp` holding `item` when `sp` led: with N and n the
    /// sightings over all and over its leads, expected = n x all / N, the factor (lead + 3) /
    /// (expected + 3), within 1/4..4. Exactly 1 for an item in neither count (never confirmed is
    /// not evidence against it) and for a species the file lacks.
    pub fn factor(&self, sp: SpeciesId, item: ItemId) -> f64 {
        let own = |s: SpeciesId| self.by.get(s.0 as usize).and_then(|x| x.as_ref());
        let Some(x) = own(sp).or_else(|| crate::sets::same_as_base(sp).and_then(own)) else { return 1.0 };
        let of = |v: &[(ItemId, f64)]| v.iter().filter(|e| e.0 == item).map(|e| e.1).sum::<f64>();
        let sum = |v: &[(ItemId, f64)]| v.iter().map(|e| e.1).sum::<f64>();
        let seen = sum(&x.all);
        let expected = if seen > 0.0 { sum(&x.lead) * of(&x.all) / seen } else { 0.0 };
        ((of(&x.lead) + LEADS_PRIOR) / (expected + LEADS_PRIOR)).clamp(LEADS_BOUNDS.0, LEADS_BOUNDS.1)
    }

    /// `factor` over its mean across the table's builds: what a world already drawn without it is
    /// worth once this member leads (team preview, where a world's lead is chosen after its
    /// builds).
    pub fn relative(&self, sp: SpeciesId, cs: &[Cand], item: ItemId) -> f64 {
        let total: f64 = cs.iter().map(|c| c.count.max(1) as f64).sum();
        if total <= 0.0 {
            return 1.0;
        }
        let mut items: Vec<ItemId> = cs.iter().map(|c| c.spec.item).collect();
        items.sort();
        items.dedup();
        let mean: f64 = items.iter().map(|&it| cs.iter().filter(|c| c.spec.item == it).map(|c| c.count.max(1) as f64).sum::<f64>() / total * self.factor(sp, it)).sum();
        self.factor(sp, item) / mean
    }
}

/// A leads file, read once per path.
pub fn leads_file(path: &str) -> Result<Arc<Leads>, String> {
    static C: OnceLock<Mutex<Vec<(String, Arc<Leads>)>>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(Vec::new()));
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, r)) = c.iter().find(|(k, _)| k == path) {
        return Ok(r.clone());
    }
    let text = crate::teams::read_file(path)?;
    let r = Arc::new(Leads::from_json(&text).map_err(|e| format!("{}: {}", path, e))?);
    c.push((path.to_string(), r.clone()));
    Ok(r)
}

/// One possible completion of their three.
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    /// preview indices in the State's team order: those entered (lead first), then the chosen
    /// unseen ones ascending
    pub slots: Vec<u8>,
    /// how many of `slots` have entered
    pub entered: usize,
    /// its weight, normalised over the completions
    pub weight: f64,
}

impl Completion {
    /// The three as a set: one bit per preview index.
    pub fn mask(&self) -> u64 {
        self.slots.iter().fold(0, |m, &s| m | 1 << s)
    }
    /// The three preview indices ascending, as digits.
    pub fn digits(&self) -> String {
        let mut s = self.slots.clone();
        s.sort();
        s.iter().map(|d| char::from(b'0' + d)).collect()
    }
}

/// The opponent's Pokemon that have entered: the lead first, then the others shown in preview
/// order.
pub fn entered(b: &Battle) -> Vec<u8> {
    let opp = &b.sides[1];
    let mut v: Vec<u8> = Vec::with_capacity(3);
    if let Some(l) = (0..6u8).find(|&i| opp.team[i as usize].was_lead) {
        v.push(l);
    }
    for i in 0..6u8 {
        if opp.team[i as usize].seen && !v.contains(&i) {
            v.push(i);
        }
    }
    v.truncate(3);
    v
}

/// Every possible completion of their three, with its weight (`rates`: None, all equal). With fewer
/// unseen preview members than places left, the one completion holds them all.
pub fn completions(b: &Battle, rates: Option<&Rates>) -> Vec<Completion> {
    let opp = &b.sides[1];
    let e = entered(b);
    let unseen: Vec<u8> = (0..6u8).filter(|&i| !e.contains(&i) && !opp.team[i as usize].seen && (opp.team[i as usize].preview.is_some() || opp.team[i as usize].species.is_some())).collect();
    let k = 3usize.saturating_sub(e.len());
    let mut picks: Vec<Vec<u8>> = Vec::new();
    if unseen.len() <= k {
        picks.push(unseen.clone());
    } else {
        // the k-subsets of the unseen in lexicographic order
        let mut idx: Vec<usize> = (0..k).collect();
        loop {
            picks.push(idx.iter().map(|&i| unseen[i]).collect());
            let Some(p) = (0..k).rev().find(|&p| idx[p] < unseen.len() - k + p) else { break };
            idx[p] += 1;
            for q in p + 1..k {
                idx[q] = idx[q - 1] + 1;
            }
        }
    }
    let mut out: Vec<Completion> = picks
        .into_iter()
        .map(|chosen| {
            let w = match rates {
                Some(r) => unseen
                    .iter()
                    .map(|&i| {
                        let m = &opp.team[i as usize];
                        let x = m.species.or(m.preview).map_or(0.5, |sp| r.rate(sp));
                        if chosen.contains(&i) {
                            x
                        } else {
                            1.0 - x
                        }
                    })
                    .product(),
                None => 1.0,
            };
            let mut slots = e.clone();
            slots.extend(chosen);
            Completion { slots, entered: e.len(), weight: w }
        })
        .collect();
    let total: f64 = out.iter().map(|c| c.weight).sum();
    let n = out.len() as f64;
    for c in out.iter_mut() {
        // rates of 0 or 1 everywhere can leave nothing: all equal then
        c.weight = if total > 0.0 { c.weight / total } else { 1.0 / n };
    }
    out
}

/// Worlds per completion: one each, then `total` less that shared by weight by largest remainder
/// (ties to the lower index) among those `open` (with a build to draw); with none open, one each.
pub fn allocate(weights: &[f64], open: &[bool], total: usize) -> Vec<usize> {
    let mut n = vec![1usize; weights.len()];
    let extra = total.saturating_sub(weights.len());
    let w_open: f64 = weights.iter().zip(open).filter(|(_, o)| **o).map(|(w, _)| *w).sum();
    if extra == 0 || w_open <= 0.0 {
        return n;
    }
    let quota: Vec<f64> = weights.iter().zip(open).map(|(w, o)| if *o { extra as f64 * w / w_open } else { 0.0 }).collect();
    let mut given = 0;
    for (i, q) in quota.iter().enumerate() {
        let f = q.floor() as usize;
        n[i] += f;
        given += f;
    }
    let mut rest: Vec<usize> = (0..weights.len()).filter(|&i| open[i]).collect();
    rest.sort_by(|&a, &b| (quota[b] - quota[b].floor()).partial_cmp(&(quota[a] - quota[a].floor())).unwrap().then(a.cmp(&b)));
    for &i in rest.iter().take(extra.saturating_sub(given)) {
        n[i] += 1;
    }
    n
}

/// One opposing Pokemon of a world.
#[derive(Clone, Debug)]
pub struct Member {
    /// preview index
    pub slot: u8,
    /// it has entered
    pub shown: bool,
    /// its build in this world
    pub guess: OppGuess,
    /// the build was not drawn: the caller gave it, or no build of the table passes (the fill made
    /// it)
    pub given: bool,
    /// candidates its draw passed over that are excluded now (`Strata::draw`)
    pub passed_over: u32,
    /// those by kind, in `EXCLUSIONS` order
    pub reasons: [u32; N_EXCLUSIONS],
    /// evidence facts dropped because no candidate passing the reveals passed them all (fact bits)
    pub dropped: u32,
    /// the build drawn had its nature and Speed points repaired to fit the turn order (`speedfix`)
    pub repaired: Option<Repair>,
    /// speed facts dropped (none passes or can be repaired)
    pub speed_dropped: u8,
    /// how the build was made (`complete::BuildKind`: given, exact, matched by function, generated)
    pub build: BuildKind,
    /// matched by function (`movefix`): the build's moves replaced by the revealed ones, (out, in)
    pub movefix: Vec<(MoveId, MoveId)>,
    /// a build short of something (moves, item, nature or points) completed by the fill
    /// (`complete`)
    pub topped: bool,
    /// the build drawn had its item replaced (`complete::rehome`): the item it held and the rule it
    /// broke (`ItemClause`), when every candidate that passes the checks breaks it
    pub replaced: Option<(ItemId, Exclusion)>,
    /// the kinds (bits in `EXCLUSIONS` order) that exclude or replace at least one candidate of its
    /// table in every world (Item Clause against the world's own draws not counted)
    pub kinds: u32,
    /// its damage facts in use (`Checks::damage`): how many, the candidates they down-weight (or
    /// exclude), whether none that passes the other checks explains them all (dropped), and how
    /// many the build drawn fails (None: not drawn from the table)
    pub damage: DamageUse,
}

/// The damage facts' use for one opposing Pokemon (`Member::damage`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamageUse {
    /// the damage facts in use
    pub facts: u8,
    /// the candidates they down-weight (or exclude)
    pub down: u32,
    /// no candidate that passes the other checks explains them all
    pub dropped: bool,
    /// how many the build drawn fails (None: not drawn from the table)
    pub fails: Option<u32>,
}

/// The bit of kind `e` in `Member::kinds`.
pub fn kind_bit(e: Exclusion) -> u32 {
    1 << EXCLUSIONS.iter().position(|x| x.0 == e).unwrap()
}

/// One guess of the opponent's three.
#[derive(Clone, Debug)]
pub struct World {
    /// index into the completions
    pub completion: usize,
    /// the three preview indices ascending, as digits
    pub three: String,
    /// its number among its completion's worlds
    pub draw: u32,
    /// its weight in the action scores
    pub weight: f64,
    /// in the State's team order
    pub members: Vec<Member>,
    /// its Mega Stone holders (`stone_holders`)
    pub holders: u8,
    /// `theirmega` (`one_mega`): None, it did not act on the worlds; true, this world's weight was
    /// multiplied by it (its three does not hold exactly one holder); false, another's was, and
    /// this one's weight only renormalised
    pub theirmega: Option<bool>,
}

impl World {
    /// Candidates passed over in all three.
    pub fn redraws(&self) -> u32 {
        self.members.iter().map(|m| m.passed_over).sum()
    }
    /// `c013-d0-r2`: the three, draw number and redraw count; `-s` and four hex digits of the
    /// repairs when a build was repaired (`speedfix`); `-m` and four hex digits of the moves
    /// swapped when a build was matched by function (`movefix`).
    pub fn id(&self) -> String {
        let mut id = format!("c{}-d{}-r{}", self.three, self.draw, self.redraws());
        let fixes: Vec<&Member> = self.members.iter().filter(|m| m.repaired.is_some()).collect();
        if !fixes.is_empty() {
            let h = fixes.iter().fold(0u64, |h, m| {
                let r = m.repaired.unwrap();
                let h = r.points.iter().fold(mix(mix(h, m.slot as u64), r.nature as u64), |h, &p| mix(h, p as u64));
                if r.item_changed() {
                    mix(h, r.item.0 as u64)
                } else {
                    h
                }
            });
            id.push_str(&format!("-s{:04x}", h & 0xffff));
        }
        let swaps: Vec<&Member> = self.members.iter().filter(|m| !m.movefix.is_empty()).collect();
        if !swaps.is_empty() {
            let h = swaps.iter().fold(0u64, |h, m| m.movefix.iter().fold(mix(h, m.slot as u64), |h, &(a, b)| mix(h, ((a.0 as u64) << 16) | b.0 as u64)));
            id.push_str(&format!("-m{:04x}", h & 0xffff));
        }
        id
    }
    /// The members' builds, in the State's team order.
    pub fn guesses(&self) -> Vec<OppGuess> {
        self.members.iter().map(|m| m.guess.clone()).collect()
    }
}

/// A fixed number in [0, 1) from a hash.
fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// One preview index's draws over the worlds holding it: every candidate in strata order, their
/// cumulative count shares, and per world (by its number in `worlds`' order) its point in [0, 1)
/// and its hash.
pub(crate) struct Strata {
    /// candidate indices: grouped by item (items by their summed count, largest first; ties: the
    /// item first in the table), then the table's order (count, largest first)
    order: Vec<usize>,
    /// the end of each one's interval, cumulative count over the total; the last is 1
    ends: Vec<f64>,
    /// per world number: its point, None when the world does not hold this preview index
    point: Vec<Option<f64>>,
    /// per world number: its hash (completion mask, draw number), for a point made afresh
    hash: Vec<u64>,
    /// per candidate, the factor on its count (`new`)
    scale: Vec<f64>,
}

/// A build's attacking class (`Checks::archetype`): 0 no damaging move, 1 physical only, 2 special
/// only, 3 both.
fn attack_class(c: &MonSpec) -> u8 {
    c.moves[..(c.nmoves as usize).min(4)].iter().fold(0, |k, m| match m.data().category {
        Category::Physical => k | 1,
        Category::Special => k | 2,
        _ => k,
    })
}

/// A build's moves in id order (`Checks::archetype`).
fn sorted_moves(c: &MonSpec) -> Vec<MoveId> {
    let mut v = c.moves[..(c.nmoves as usize).min(4)].to_vec();
    v.sort();
    v
}

/// Most steps of a draw's chain before the candidates that pass share its last point by count.
const CHAIN: usize = 64;

impl Strata {
    /// `holds`: per world number, (whether it holds this preview index, its weight, its hash:
    /// (completion mask, draw number)); `key` the draws' key; `scale` per candidate, the factor on
    /// its count in the draws (the damage facts' down-weighting; 1 each otherwise), not in the
    /// order.
    pub(crate) fn new(cs: &[Cand], holds: &[(bool, f64, u64)], key: u64, slot: u8, scale: &[f64], archetype: bool) -> Strata {
        let mut by_item: Vec<(ItemId, u64, usize)> = Vec::new();
        for (k, c) in cs.iter().enumerate() {
            match by_item.iter_mut().find(|x| x.0 == c.spec.item) {
                Some(x) => x.1 += c.count.max(1) as u64,
                None => by_item.push((c.spec.item, c.count.max(1) as u64, k)),
            }
        }
        let rank = |it: ItemId| by_item.iter().find(|x| x.0 == it).map_or((0, 0), |x| (x.1, x.2));
        let mut order: Vec<usize> = (0..cs.len()).collect();
        if archetype {
            // within an item: by attacking class (summed count), then by move set (summed count),
            // then the table's order; ties by the first met
            let class: Vec<u8> = cs.iter().map(|c| attack_class(&c.spec)).collect();
            let moveset: Vec<Vec<MoveId>> = cs.iter().map(|c| sorted_moves(&c.spec)).collect();
            // per candidate: (summed count, first index) of its item's builds of its class, and of
            // its move set
            let mut keys: Vec<((u64, usize), (u64, usize), (u64, usize))> = Vec::with_capacity(cs.len());
            for k in 0..cs.len() {
                let it = cs[k].spec.item;
                let (mut c1, mut f1, mut c2, mut f2) = (0u64, usize::MAX, 0u64, usize::MAX);
                for j in 0..cs.len() {
                    if cs[j].spec.item != it {
                        continue;
                    }
                    if class[j] == class[k] {
                        c1 += cs[j].count.max(1) as u64;
                        f1 = f1.min(j);
                    }
                    if moveset[j] == moveset[k] {
                        c2 += cs[j].count.max(1) as u64;
                        f2 = f2.min(j);
                    }
                }
                keys.push((rank(it), (c1, f1), (c2, f2)));
            }
            order.sort_by(|&a, &b| {
                let (ka, kb) = (&keys[a], &keys[b]);
                kb.0 .0.cmp(&ka.0 .0).then(ka.0 .1.cmp(&kb.0 .1)).then(kb.1 .0.cmp(&ka.1 .0)).then(ka.1 .1.cmp(&kb.1 .1)).then(kb.2 .0.cmp(&ka.2 .0)).then(ka.2 .1.cmp(&kb.2 .1)).then(a.cmp(&b))
            });
        } else {
            order.sort_by(|&a, &b| {
                let (ra, rb) = (rank(cs[a].spec.item), rank(cs[b].spec.item));
                rb.0.cmp(&ra.0).then(ra.1.cmp(&rb.1)).then(a.cmp(&b))
            });
        }
        let w = |k: usize| cs[k].count.max(1) as f64 * scale.get(k).copied().unwrap_or(1.0);
        let total: f64 = order.iter().map(|&k| w(k)).sum();
        let mut run = 0.0;
        let mut ends: Vec<f64> = order
            .iter()
            .map(|&k| {
                run += w(k);
                run / total
            })
            .collect();
        if let Some(e) = ends.last_mut() {
            *e = 1.0;
        }
        // the worlds holding it, in an order of their own (a permutation per preview index, so that
        // two Pokemon's draws are not paired by their places in the strata), one after another on
        // [0, 1), each over a length its weight's share; its point the middle of its length, all
        // moved by one offset
        let mut mine: Vec<(u64, usize)> = holds.iter().enumerate().filter(|(_, h)| h.0).map(|(g, h)| (mix(mix(key, 0x5_7a7a ^ slot as u64), h.2), g)).collect();
        mine.sort();
        let wsum: f64 = mine.iter().map(|&(_, g)| holds[g].1.max(0.0)).sum();
        let w = |g: usize| if wsum > 0.0 { holds[g].1.max(0.0) / wsum } else { 1.0 / mine.len() as f64 };
        let offset = unit(mix(mix(key, 0x0ff5_e7ab), slot as u64));
        let mut point = vec![None; holds.len()];
        let mut at = 0.0;
        for &(_, g) in &mine {
            let x = at + w(g) / 2.0 + offset;
            point[g] = Some(x - x.floor());
            at += w(g);
        }
        let hash = holds.iter().map(|h| mix(mix(key, slot as u64), h.2)).collect();
        Strata { order, ends, point, hash, scale: scale.to_vec() }
    }

    /// The place in `order` whose interval holds `p`.
    fn place(&self, p: f64) -> usize {
        self.ends.partition_point(|&e| e <= p).min(self.order.len() - 1)
    }

    /// World `g`'s draw: the candidate whose interval holds its point; while that one is `bad`, the
    /// point's place inside that interval, read on the whole order again (a fresh point from the
    /// world's hash when the intervals read so far leave too few bits of it). Each candidate thus
    /// takes a share of the worlds in proportion to its count among those that pass, and a world
    /// changes only when a candidate on its chain does. After `CHAIN` steps the candidates that
    /// pass share the last point by count. (the candidate, those passed over in order, each once);
    /// None when the world does not hold this index or none passes.
    pub(crate) fn draw(&self, g: usize, cs: &[Cand], bad: &dyn Fn(usize) -> bool) -> Option<(usize, Vec<usize>)> {
        let mut p = self.point.get(g).copied().flatten()?;
        if self.order.is_empty() || self.order.iter().all(|&k| bad(k)) {
            return None;
        }
        let mut passed: Vec<usize> = Vec::new();
        let mut zoom = 1.0f64;
        for step in 0..CHAIN {
            let q = self.place(p);
            let k = self.order[q];
            if !bad(k) {
                return Some((k, passed));
            }
            if !passed.contains(&k) {
                passed.push(k);
            }
            let lo = if q == 0 { 0.0 } else { self.ends[q - 1] };
            let len = self.ends[q] - lo;
            zoom *= len;
            p = if zoom > 1e-9 && len > 0.0 {
                ((p - lo) / len).clamp(0.0, 1.0 - f64::EPSILON)
            } else {
                zoom = 1.0;
                unit(mix(self.hash[g], step as u64 + 1))
            };
        }
        let ok: Vec<usize> = self.order.iter().copied().filter(|&k| !bad(k)).collect();
        let w = |k: usize| cs[k].count.max(1) as f64 * self.scale.get(k).copied().unwrap_or(1.0);
        let total: f64 = ok.iter().map(|&k| w(k)).sum();
        let mut run = 0.0;
        let k = ok
            .iter()
            .copied()
            .find(|&k| {
                run += w(k);
                run / total > p
            })
            .unwrap_or(*ok.last().unwrap());
        Some((k, passed))
    }
}

/// The items the opposing Pokemon other than preview index `slot` are known to hold or to have had:
/// shown, used up (a Berry eaten, a Focus Sash spent), knocked off or Mega Evolved with (Item
/// Clause).
pub fn known_items(b: &Battle, slot: u8) -> Vec<ItemId> {
    (0..6u8)
        .filter(|&j| j != slot)
        .filter_map(|j| match b.sides[1].team[j as usize].item {
            ItemState::Held(i) | ItemState::Gone(Some(i)) if !i.is_none() => Some(i),
            _ => None,
        })
        .collect()
}

/// One preview index's candidates: the table's (`exact`), or, when none agrees with the reveals and
/// `movefix` is on, those that agree by function with the revealed moves put in (`matched`), each
/// at its table build's count; per candidate its swaps; for matched candidates the table's builds
/// passed over first, by kind.
struct SlotCands<'a> {
    cands: std::borrow::Cow<'a, [Cand]>,
    swaps: Vec<Vec<(MoveId, MoveId)>>,
    matched: bool,
    pre_passed: u32,
    pre_reasons: [u32; N_EXCLUSIONS],
}

impl<'a> SlotCands<'a> {
    fn new(m: &MonState, all: &'a [Cand], free: bool, movefix: bool) -> SlotCands<'a> {
        let exact = SlotCands { cands: std::borrow::Cow::Borrowed(all), swaps: vec![Vec::new(); all.len()], matched: false, pre_passed: 0, pre_reasons: [0; N_EXCLUSIONS] };
        if all.is_empty() || !movefix || all.iter().any(|c| excluded(m, 0, &c.spec, free).is_none()) {
            return exact;
        }
        let rev = revealed_moves(m);
        let (mut cands, mut swaps) = (Vec::new(), Vec::new());
        let mut pre_reasons = [0u32; N_EXCLUSIONS];
        for c in all {
            if let Some(e) = excluded(m, 0, &c.spec, free) {
                pre_reasons[EXCLUSIONS.iter().position(|x| x.0 == e).unwrap()] += 1;
            }
            if let Some((s, sw)) = match_moves(&rev, &c.spec) {
                if excluded(m, 0, &s, free).is_none() {
                    cands.push(Cand { spec: s, count: c.count });
                    swaps.push(sw);
                }
            }
        }
        if cands.is_empty() {
            return exact;
        }
        SlotCands { cands: std::borrow::Cow::Owned(cands), swaps, matched: true, pre_passed: all.len() as u32, pre_reasons }
    }
}

/// What every world of a Battle shares, per preview index: its candidates, the evidence facts used
/// (and dropped), the speed facts' use, why each candidate fails a check other than Item Clause
/// against the world's own draws (None: it passes them all; the same in every world), and which
/// candidates are drawn with their item replaced (every candidate that passes the checks breaks an
/// item rule: `rehome`).
struct Prep<'a> {
    slots: Vec<SlotCands<'a>>,
    facts: Vec<(u32, u32)>,
    speed: Vec<SpeedUse>,
    why_static: Vec<Vec<Option<Exclusion>>>,
    rehome: Vec<Vec<Option<Exclusion>>>,
    /// per preview index, `Member::kinds`
    kinds: Vec<u32>,
    /// per preview index and candidate: the damage facts it fails, and the factor on its count in
    /// the draws
    fails: Vec<Vec<u32>>,
    scale: Vec<Vec<f64>>,
    /// per preview index, the damage facts' use (`Member::damage`, without `fails`)
    damage: Vec<DamageUse>,
}

/// The item candidate `k` is drawn with: its own, or the one the speed repair gave it (the Scarf
/// fallback).
fn eff_item(cs: &[Cand], su: &SpeedUse, k: usize) -> ItemId {
    su.repairs.as_ref().and_then(|r| r[k]).map_or(cs[k].spec.item, |r| r.item)
}

/// Candidate `k` as drawn before Item Clause: repaired when the speed facts' use repairs it.
fn eff_spec(cs: &[Cand], su: &SpeedUse, k: usize) -> MonSpec {
    match su.repairs.as_ref().and_then(|r| r[k]) {
        Some(r) => repaired(&cs[k].spec, &r),
        None => cs[k].spec,
    }
}

/// Whether the builds holding an item another of theirs is known to have had are passed over before
/// the draw, or drawn with that item replaced when nothing else is left: with `Checks::clause`,
/// while items cannot have changed hands (an item received by Trick is not one of theirs) and no
/// Illusion is possible on their side (an item shown under a disguise may be another's). Else the
/// rule is dropped when it leaves nothing, and in each world, while items cannot have changed
/// hands, the item counts as its holder's draw (`worlds`), so no world holds it twice either way.
pub fn hard_clause(b: &Battle, checks: Checks, free: bool) -> bool {
    checks.clause && !free && !battle::speed::illusion_possible(b)
}

/// The items no member other than preview index `slot` may be given: those another of theirs is
/// known to have had when `hard_clause`, else none.
pub fn hard_items(b: &Battle, slot: u8, checks: Checks, free: bool) -> Vec<ItemId> {
    if hard_clause(b, checks, free) {
        known_items(b, slot)
    } else {
        Vec::new()
    }
}

fn prep<'a>(b: &Battle, table: &'a BuildTable, given: &dyn Fn(u8) -> bool, checks: Checks, free: bool) -> Prep<'a> {
    let opp = &b.sides[1];
    // candidates per preview index; none: the fill
    let slots: Vec<SlotCands> = (0..6u8)
        .map(|i| {
            let m = &opp.team[i as usize];
            let all: &[Cand] = match m.species.or(m.preview) {
                Some(sp) if !given(i) => table.get(sp),
                _ => &[],
            };
            SlotCands::new(m, all, free, checks.movefix)
        })
        .collect();
    let cands: Vec<&[Cand]> = slots.iter().map(|s| &s.cands[..]).collect();
    // the facts used per preview index, and those dropped
    let facts: Vec<(u32, u32)> = (0..6usize).map(|i| usable_facts(&opp.team[i], b.facts.mons[i] & checks.mask(), cands[i], free)).collect();
    // the item-effect facts no candidate passes: met by replacing the drawn build's item
    // (`item_rehome`), so the candidates are excluded by the other facts only
    let item_re: Vec<u32> = (0..6usize).map(|i| item_rehome(&opp.team[i], facts[i].0, cands[i], free)).collect();
    let ex: Vec<u32> = (0..6usize).map(|i| facts[i].0 & !item_re[i]).collect();
    let speed: Vec<SpeedUse> = (0..6usize).map(|i| speed_use(b, i, cands[i], ex[i], checks, free)).collect();
    // the damage facts in use, and per candidate (as repaired) how many it fails
    let dmg: Vec<Vec<battle::facts_damage::DamageFact>> = (0..6usize).map(|i| if checks.damage && !free { b.damage.of(i).copied().collect() } else { Vec::new() }).collect();
    let fails: Vec<Vec<u32>> = (0..6usize)
        .map(|i| (0..cands[i].len()).map(|k| if dmg[i].is_empty() { 0 } else { crate::damage::failures(b, &dmg[i], i as u8, &eff_spec(cands[i], &speed[i], k)) }).collect())
        .collect();
    // repairing: a candidate passing the other checks counts when it can be repaired
    let why_static: Vec<(Vec<Option<Exclusion>>, Vec<Option<Exclusion>>)> = (0..6usize)
        .map(|i| {
            let (u, cs, m) = (&speed[i], cands[i], &opp.team[i]);
            let mut why: Vec<Option<Exclusion>> = (0..cs.len())
                .map(|k| {
                    excluded(m, ex[i], &cs[k].spec, free).or_else(|| match &u.repairs {
                        Some(r) => r[k].is_none().then_some(Exclusion::Speed),
                        None => speed_excluded(&u.facts, &cs[k].spec, free).map(|_| Exclusion::Speed),
                    })
                })
                .collect();
            // the damage facts: hard, a candidate that fails one is excluded while another passes
            // them all
            if checks.damage_hard && !dmg[i].is_empty() {
                let min = (0..cs.len()).filter(|&k| why[k].is_none()).map(|k| fails[i][k]).min();
                if min == Some(0) {
                    for k in 0..cs.len() {
                        if why[k].is_none() && fails[i][k] > 0 {
                            why[k] = Some(Exclusion::Damage);
                        }
                    }
                }
            }
            // Item Clause against the items another of theirs is known to have had: while a
            // candidate passes every check and it, those that break it are passed over; else they
            // are drawn with their item replaced (`clause`), or, without `clause`, the rule is
            // dropped
            let taken = known_items(b, i as u8);
            // the item it showed is the battle's word, whatever the rule says of it
            let own = match m.item {
                ItemState::Held(x) | ItemState::Gone(Some(x)) => Some(x),
                _ => None,
            };
            let item_k = |k: usize| eff_item(cs, u, k);
            let held = |k: usize| !item_k(k).is_none() && taken.contains(&item_k(k)) && (own != Some(item_k(k)) || !checks.clause);
            // the item-effect facts no candidate passes: each drawn build that fails one has its
            // item replaced
            let mut re: Vec<Option<Exclusion>> = (0..cs.len()).map(|k| if why[k].is_none() && item_re[i] != 0 { evidence(item_re[i], &eff_spec(cs, u, k), free) } else { None }).collect();
            if (0..cs.len()).any(|k| why[k].is_none() && !held(k)) {
                for k in 0..cs.len() {
                    if why[k].is_none() && held(k) {
                        why[k] = Some(Exclusion::ItemClause);
                    }
                }
            } else if hard_clause(b, checks, free) {
                for k in 0..cs.len() {
                    if why[k].is_none() && held(k) {
                        re[k] = re[k].or(Some(Exclusion::ItemClause));
                    }
                }
            }
            (why, re)
        })
        .collect();
    let (why_static, rehome): (Vec<_>, Vec<_>) = why_static.into_iter().unzip();
    let mut kinds: Vec<u32> = why_static.iter().zip(&rehome).map(|(w, r): (&Vec<Option<Exclusion>>, &Vec<Option<Exclusion>>)| w.iter().chain(r.iter()).flatten().fold(0, |k, e| k | kind_bit(*e))).collect();
    // soft: per fact failed, its count times `SOFT` (every candidate's own: a reveal elsewhere
    // moves no interval); none that passes the checks explains them all: named dropped
    let mut scale: Vec<Vec<f64>> = Vec::with_capacity(6);
    let mut damage: Vec<DamageUse> = Vec::with_capacity(6);
    for i in 0..6usize {
        let n = cands[i].len();
        let open: Vec<usize> = (0..n).filter(|&k| why_static[i][k].is_none() || why_static[i][k] == Some(Exclusion::Damage)).collect();
        let min = open.iter().map(|&k| fails[i][k]).min().unwrap_or(0);
        // speed ties (`speedfix::TIE`): per fact a candidate as drawn explains only by a tie, its
        // share halved
        let mut sc: Vec<f64> = (0..n).map(|k| if speed[i].facts.is_empty() { 1.0 } else { tie_factor(&speed[i].facts, &eff_spec(cands[i], &speed[i], k), free) }).collect();
        let mut down = 0;
        if !dmg[i].is_empty() {
            for k in 0..n {
                if !checks.damage_hard && checks.likelihood {
                    // the share of the rolls that give each hit (a fact failed: `SOFT`, as below)
                    sc[k] *= crate::damage::likelihood(b, &dmg[i], i as u8, &eff_spec(cands[i], &speed[i], k));
                } else if !checks.damage_hard && fails[i][k] > 0 {
                    sc[k] *= crate::damage::SOFT.powi(fails[i][k] as i32);
                }
            }
            down = open.iter().filter(|&&k| fails[i][k] > min).count() as u32;
        }
        if down > 0 {
            kinds[i] |= kind_bit(Exclusion::Damage);
        }
        damage.push(DamageUse { facts: dmg[i].len() as u8, down, dropped: !open.is_empty() && min > 0, fails: None });
        scale.push(sc);
    }
    Prep { slots, facts, speed, why_static, rehome, kinds, fails, scale, damage }
}

/// Per opposing Pokemon of worlds `ws` (each a weight and its members; of Battle `b`, drawn from
/// `table` with `checks`; `given` as `worlds`) that has candidates passing every check but Item
/// Clause: its preview index and per item (item, its weight share over the worlds holding it, its
/// count share among those candidates), items by table share then world share, largest first (ties:
/// the table's order). An item no world drew has world share 0; one only the fill or Item Clause
/// brought has table share 0.
pub fn item_shares(b: &Battle, table: &BuildTable, ws: &[(f64, &[Member])], given: &dyn Fn(u8) -> bool, checks: Checks) -> Vec<(u8, Vec<(ItemId, f64, f64)>)> {
    let free = items_may_move(b);
    let p = prep(b, table, given, checks, free);
    let mut out = Vec::new();
    for i in 0..6u8 {
        let cs = &p.slots[i as usize].cands;
        let pass: Vec<usize> = (0..cs.len()).filter(|&k| p.why_static[i as usize][k].is_none()).collect();
        if pass.is_empty() {
            continue;
        }
        let mut rows: Vec<(ItemId, f64, f64)> = Vec::new();
        let total: f64 = pass.iter().map(|&k| cs[k].count.max(1) as f64).sum();
        for &k in &pass {
            let it = cs[k].spec.item;
            let x = cs[k].count.max(1) as f64 / total;
            match rows.iter_mut().find(|r| r.0 == it) {
                Some(r) => r.2 += x,
                None => rows.push((it, 0.0, x)),
            }
        }
        let held: Vec<(f64, ItemId)> = ws.iter().filter_map(|(w, ms)| ms.iter().find(|m| m.slot == i).map(|m| (*w, m.guess.item.unwrap_or(ItemId::NONE)))).collect();
        let wsum: f64 = held.iter().map(|h| h.0).sum();
        if held.is_empty() {
            continue;
        }
        for (w, it) in held {
            let x = if wsum > 0.0 { w / wsum } else { 0.0 };
            match rows.iter_mut().find(|r| r.0 == it) {
                Some(r) => r.1 += x,
                None => rows.push((it, x, 0.0)),
            }
        }
        // stable: ties keep the table's order
        rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap().then(b.1.partial_cmp(&a.1).unwrap()));
        out.push((i, rows));
    }
    out
}

/// The worlds of Battle `b` (see the header). `fill`: the `fill` option (placeholders) for builds
/// the fill makes (`complete::fill_build`); `given`: the caller gives its build
/// (`players::view::opp_build`), kept as `lookahead::base_guess` has it (completed when short of
/// something); `checks`: the evidence used and `movefix`. Every member's build is complete
/// (`complete::problems`; asserted in debug builds).
#[allow(clippy::too_many_arguments)]
pub fn worlds(b: &Battle, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64, fill: u8, given: &dyn Fn(u8) -> bool, checks: Checks) -> Vec<World> {
    worlds_full(b, table, n, rates, None, key, fill, given, checks, None)
}

/// A factor on a candidate's count in the draws, per preview index and build (`worlds_scaled`).
pub type Scale<'a> = &'a dyn Fn(u8, &MonSpec) -> f64;

/// `Checks::cover`: per candidate of one preview index's `cs` (its count times `scale`, those that
/// `pass`), the factor on its count that gives the proposal, and its importance ratio (its count
/// share over its proposal share among those that pass; 1 for the others). The proposal: the items'
/// count shares raised to `tau`, an item whose share is at least `floor` (when above 0) given at
/// least 1/`m` (`m` the worlds holding the index), normalised; within an item, its builds' counts
/// raised to `tau`, normalised to the item's share.
pub fn cover_ratios(cs: &[Cand], scale: &[f64], pass: &[bool], tau: f64, floor: f64, m: usize) -> (Vec<f64>, Vec<f64>) {
    let n = cs.len();
    let p: Vec<f64> = (0..n).map(|k| if pass[k] { cs[k].count.max(1) as f64 * scale.get(k).copied().unwrap_or(1.0) } else { 0.0 }).collect();
    let total: f64 = p.iter().sum();
    let (mut r, mut ratio) = (vec![1.0; n], vec![1.0; n]);
    if !(total > 0.0) {
        return (r, ratio);
    }
    // items in the order first met: (item, count share, proposal share, sum of p^tau)
    let mut items: Vec<(ItemId, f64, f64, f64)> = Vec::new();
    for k in (0..n).filter(|&k| pass[k] && p[k] > 0.0) {
        let it = cs[k].spec.item;
        match items.iter_mut().find(|x| x.0 == it) {
            Some(x) => {
                x.1 += p[k] / total;
                x.3 += p[k].powf(tau);
            }
            None => items.push((it, p[k] / total, 0.0, p[k].powf(tau))),
        }
    }
    let qs: f64 = items.iter().map(|x| x.1.powf(tau)).sum();
    for x in items.iter_mut() {
        x.2 = x.1.powf(tau) / qs;
    }
    if floor > 0.0 && m > 0 {
        let least = 1.0 / m as f64;
        let mut fixed = vec![false; items.len()];
        for _ in 0..4 {
            for (j, x) in items.iter().enumerate() {
                if x.1 >= floor && x.2 < least {
                    fixed[j] = true;
                }
            }
            let nf = fixed.iter().filter(|f| **f).count() as f64;
            let left = 1.0 - nf * least;
            if nf == 0.0 || left <= 0.0 {
                break;
            }
            let rest: f64 = items.iter().zip(&fixed).filter(|(_, f)| !**f).map(|(x, _)| x.2).sum();
            for (j, x) in items.iter_mut().enumerate() {
                x.2 = if fixed[j] { least } else if rest > 0.0 { x.2 * left / rest } else { 0.0 };
            }
        }
    }
    for k in (0..n).filter(|&k| pass[k] && p[k] > 0.0) {
        let x = items.iter().find(|x| x.0 == cs[k].spec.item).unwrap();
        let q = x.2 * p[k].powf(tau) / x.3;
        let own = p[k] / total;
        if q > 0.0 {
            r[k] = q / own;
            ratio[k] = own / q;
        }
    }
    (r, ratio)
}

/// `worlds` with `scale`, a factor on each candidate's count in the draws (None: `worlds`, bit for
/// bit).
#[allow(clippy::too_many_arguments)]
pub fn worlds_scaled(b: &Battle, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64, fill: u8, given: &dyn Fn(u8) -> bool, checks: Checks, scale_by: Option<Scale>) -> Vec<World> {
    worlds_full(b, table, n, rates, None, key, fill, given, checks, scale_by)
}


/// `worlds` with a `leads` file: each candidate build of the Pokemon that led has its count in the
/// draws multiplied by its item's factor (`Leads::factor`), for the whole battle; what excludes a
/// candidate (an item shown, the facts) is unchanged. None: `worlds` bit for bit.
#[allow(clippy::too_many_arguments)]
pub fn worlds_led(b: &Battle, table: &BuildTable, n: usize, rates: Option<&Rates>, leads: Option<&Leads>, key: u64, fill: u8, given: &dyn Fn(u8) -> bool, checks: Checks) -> Vec<World> {
    worlds_full(b, table, n, rates, leads, key, fill, given, checks, None)
}

/// `worlds` with both a `leads` file (`worlds_led`) and a factor on each candidate's count
/// (`worlds_scaled`).
#[allow(clippy::too_many_arguments)]
pub fn worlds_full(b: &Battle, table: &BuildTable, n: usize, rates: Option<&Rates>, leads: Option<&Leads>, key: u64, fill: u8, given: &dyn Fn(u8) -> bool, checks: Checks, scale_by: Option<Scale>) -> Vec<World> {
    let opp = &b.sides[1];
    let free = items_may_move(b);
    let hard = hard_clause(b, checks, free);
    let comps = completions(b, rates);
    let prior = table.prior();
    let Prep { slots, facts, speed, why_static, rehome: rehome_static, kinds, fails, mut scale, damage } = prep(b, table, given, checks, free);
    let cands: Vec<&[Cand]> = slots.iter().map(|s| &s.cands[..]).collect();
    if let Some(l) = leads {
        for i in (0..6usize).filter(|&i| opp.team[i].was_lead) {
            if let Some(sp) = opp.team[i].species.or(opp.team[i].preview) {
                for (x, c) in scale[i].iter_mut().zip(cands[i]) {
                    *x *= l.factor(sp, c.spec.item);
                }
            }
        }
    }
    if let Some(f) = scale_by {
        for i in 0..6usize {
            for (k, c) in cands[i].iter().enumerate() {
                scale[i][k] *= f(i as u8, &c.spec);
            }
        }
    }
    let drawable = |i: u8| why_static[i as usize].iter().any(|w| w.is_none());
    let open: Vec<bool> = comps.iter().map(|c| c.slots.iter().any(|&i| drawable(i))).collect();
    let weights: Vec<f64> = comps.iter().map(|c| c.weight).collect();
    let per = allocate(&weights, &open, n.max(comps.len()));
    // the speed facts the fill reads (all of them: it repairs or drops them itself)
    let speed_facts: Vec<Vec<SpeedFact>> = (0..6usize).map(|i| speed_facts(b, i, checks, free)).collect();
    // the worlds by number: (completion, draw)
    let seq: Vec<(usize, usize)> = per.iter().enumerate().flat_map(|(ci, &k)| (0..k).map(move |j| (ci, j))).collect();
    // per preview index, the strata its worlds draw from (`cover`: from the proposal, with each
    // candidate's importance ratio)
    let mut ratios: Vec<Vec<f64>> = vec![Vec::new(); 6];
    let strata: Vec<Strata> = (0..6u8)
        .map(|i| {
            let holds: Vec<(bool, f64, u64)> = seq.iter().map(|&(ci, j)| (comps[ci].slots.contains(&i), comps[ci].weight / per[ci] as f64, mix(comps[ci].mask(), j as u64))).collect();
            if checks.cover > 0.0 {
                let pass: Vec<bool> = why_static[i as usize].iter().map(|w| w.is_none()).collect();
                let m = holds.iter().filter(|h| h.0).count();
                let (r, ratio) = cover_ratios(cands[i as usize], &scale[i as usize], &pass, checks.cover.min(1.0), checks.coverfloor, m);
                ratios[i as usize] = ratio;
                let sc: Vec<f64> = scale[i as usize].iter().zip(&r).map(|(a, b)| a * b).collect();
                return Strata::new(cands[i as usize], &holds, key, i, &sc, checks.archetype);
            }
            Strata::new(cands[i as usize], &holds, key, i, &scale[i as usize], checks.archetype)
        })
        .collect();
    // `choices`: the damage facts where they hit ours, per preview index, and the likelihoods met
    // so far
    let reweigh = checks.cover > 0.0 || checks.choices > 0.0;
    let theirs: Vec<Vec<battle::facts_damage::DamageFact>> = (0..6usize).map(|i| if checks.choices > 0.0 && !free { b.damage.of(i).filter(|f| f.by_them).copied().collect() } else { Vec::new() }).collect();
    let mut lik_cache: Vec<(u8, MonSpec, f64)> = Vec::new();
    let mut factors: Vec<f64> = Vec::new();
    let mut out = Vec::with_capacity(per.iter().sum());
    let mut g = 0usize;
    for (ci, comp) in comps.iter().enumerate() {
        let mut by_index = comp.slots.clone();
        by_index.sort();
        for j in 0..per[ci] {
            let mut factor = 1.0f64;
            let mut drawn: Vec<ItemId> = Vec::new();
            let mut members: Vec<Member> = Vec::with_capacity(3);
            for &slot in &by_index {
                let m = &opp.team[slot as usize];
                // the items another member of this world showed, when its build must hold them
                // (items cannot have changed hands): this world gives them to it, so Item Clause in
                // the world counts them as drawn whatever the order (`clause`; under `hard_clause`
                // they are passed over already)
                let reserved: Vec<ItemId> = if checks.clause && !free && !hard {
                    by_index.iter().filter(|&&o| o != slot).filter_map(|&o| match opp.team[o as usize].item {
                        ItemState::Held(x) | ItemState::Gone(Some(x)) if !x.is_none() => Some(x),
                        _ => None,
                    }).collect()
                } else {
                    Vec::new()
                };
                let shown = comp.slots.iter().position(|&s| s == slot).map_or(false, |p| p < comp.entered);
                let (used, dropped) = facts[slot as usize];
                let su = &speed[slot as usize];
                let sc = &slots[slot as usize];
                let taken = known_items(b, slot);
                let hard_list = hard_items(b, slot, checks, free);
                let cx = Ctx { prior, fill, facts: used, speed: &speed_facts[slot as usize], speedfix: checks.speedfix, speedhp: checks.speedhp, free, hard: &hard_list };
                let is_given = given(slot);
                let mut mem = Member { slot, shown, guess: crate::lookahead::base_guess(b, slot, fill), given: true, passed_over: 0, reasons: [0; N_EXCLUSIONS], dropped, repaired: None, speed_dropped: su.dropped, build: if is_given { BuildKind::Given } else { BuildKind::Generated }, movefix: Vec::new(), topped: false, replaced: None, kinds: kinds[slot as usize], damage: damage[slot as usize] };
                let cs = cands[slot as usize];
                let mut picked = false;
                if !cs.is_empty() {
                    // the stratified draw (`Strata::draw`): a candidate fails a check, or holds an
                    // item a build drawn before in this world holds (Item Clause, unless no
                    // candidate that passes the checks would be left)
                    let why = &why_static[slot as usize];
                    let item_k = |k: usize| eff_item(cs, su, k);
                    let clause = |k: usize| !item_k(k).is_none() && (drawn.contains(&item_k(k)) || reserved.contains(&item_k(k)));
                    let use_clause = (0..cs.len()).any(|k| why[k].is_none() && !clause(k));
                    let bad = |k: usize| why[k].is_some() || (use_clause && clause(k));
                    let pick = strata[slot as usize].draw(g, cs, &bad);
                    mem.reasons = sc.pre_reasons;
                    let mut passed = sc.pre_passed;
                    let over: Vec<usize> = match &pick {
                        Some((_, over)) => over.clone(),
                        // none passes: every candidate passed over
                        None => (0..cs.len()).collect(),
                    };
                    for &k in &over {
                        let e = why[k].unwrap_or(Exclusion::ItemClause);
                        mem.reasons[EXCLUSIONS.iter().position(|x| x.0 == e).unwrap()] += 1;
                        passed += 1;
                    }
                    mem.passed_over = passed;
                    if let Some((k, _)) = pick {
                        let mut fix = su.repairs.as_ref().and_then(|r| r[k]);
                        let mut s = match &fix {
                            Some(r) => repaired(&cs[k].spec, r),
                            None => cs[k].spec,
                        };
                        // Item Clause left no candidate that keeps it: the table's build with its
                        // item replaced (`complete::rehome`, an item that fits the speed facts
                        // first); a speed repair made for the old item is made again for the new
                        // one, and when none fits, the speed facts are dropped as for any build
                        // that cannot be repaired. Against the items of the other members of this
                        // world (drawn, or shown and so theirs here) the rule holds whatever else:
                        // two holders of one item are true under no guess
                        let why_re = rehome_static[slot as usize][k].or_else(|| (checks.clause && !use_clause && clause(k)).then_some(Exclusion::ItemClause));
                        if let Some(e) = why_re {
                            let rx = Ctx { speed: &su.facts, ..cx };
                            let from = cs[k].spec.item;
                            let mut soft = drawn.clone();
                            soft.extend(reserved.iter().copied());
                            s = rehome(m, &cs[k].spec, &hard_list, &soft, &rx);
                            fix = None;
                            if !su.facts.is_empty() && speed_fails(&su.facts, &s, free) {
                                match repair_with(&s, &su.facts, checks.speedhp).filter(|_| checks.speedfix) {
                                    Some(r) => {
                                        s = repaired(&s, &r);
                                        fix = Some(r);
                                    }
                                    None => mem.speed_dropped = mem.speed_dropped.max(su.facts.len() as u8),
                                }
                            }
                            // only an item that changed is a replacement (the battle's word can
                            // force it back)
                            if s.item != from {
                                mem.replaced = Some((from, e));
                            }
                        }
                        mem.repaired = fix;
                        if let Some(x) = ratios[slot as usize].get(k) {
                            factor *= x;
                        }
                        if !theirs[slot as usize].is_empty() {
                            let l = match lik_cache.iter().find(|c| c.0 == slot && c.1 == s) {
                                Some(c) => c.2,
                                None => {
                                    let l = crate::damage::choice_likelihood(b, &theirs[slot as usize], slot, &s, checks.choicebeta).max(CHOICE_FLOOR).powf(checks.choices);
                                    lik_cache.push((slot, s, l));
                                    l
                                }
                            };
                            factor *= l;
                        }
                        if mem.damage.facts > 0 {
                            mem.damage.fails = Some(fails[slot as usize][k]);
                        }
                        mem.given = false;
                        mem.build = if sc.matched { BuildKind::Matched } else { BuildKind::Exact };
                        mem.movefix = sc.swaps[k].clone();
                        mem.guess = OppGuess { slot, moves: s.moves[..s.nmoves as usize].to_vec(), item: Some(s.item), ability: Some(s.ability), nature: Some(s.nature), points: Some(s.evs), gender: None };
                        picked = true;
                    }
                }
                let mut clause_taken = taken.clone();
                clause_taken.extend(drawn.iter().copied());
                if !picked && !is_given {
                    // no build of the table: the fill makes one from what it revealed
                    let f = fill_build(m, &OppGuess { slot, ..OppGuess::default() }, &clause_taken, &cx);
                    mem.guess = f.guess;
                    mem.repaired = f.repaired;
                    mem.speed_dropped = mem.speed_dropped.max(f.speed_dropped);
                } else if !problems(m, &mem.guess, free).is_empty() {
                    // a drawn or given build short of something: completed, all it holds kept
                    let f = fill_build(m, &mem.guess, &clause_taken, &cx);
                    mem.guess = f.guess;
                    mem.topped = true;
                }
                debug_assert!(problems(m, &mem.guess, free).is_empty(), "an incomplete build in a world: {:?} {:?}", mem.guess, problems(m, &mem.guess, free));
                if let Some(it) = mem.guess.item.filter(|i| !i.is_none()) {
                    drawn.push(it);
                }
                members.push(mem);
            }
            // the State's team order
            members.sort_by_key(|x| comp.slots.iter().position(|&s| s == x.slot));
            let holders = stone_holders(b, &members);
            out.push(World { completion: ci, three: comp.digits(), draw: j as u32, weight: comp.weight / per[ci] as f64, members, holders, theirmega: None });
            factors.push(factor);
            g += 1;
        }
    }
    if reweigh {
        // every world's weight times its factor, then all by one number so that they sum as before
        // (not per completion: a completion of one or two worlds would cancel its own ratios, and
        // its draws from the proposal would stand uncorrected)
        let before: f64 = out.iter().map(|w| w.weight).sum();
        let after: f64 = out.iter().zip(&factors).map(|(w, f)| w.weight * f).sum();
        if after > 0.0 && after.is_finite() {
            for (w, f) in out.iter_mut().zip(&factors) {
                w.weight = w.weight * f * before / after;
            }
        }
    }
    one_mega(&mut out, checks.theirmega);
    out
}

/// Opposing Pokemon `m` holds a Mega Stone in a world whose build for it is `g`: it Mega Evolved,
/// or the item the Battle shows for it (held, or used up or removed) is a Mega Stone of its
/// species, or, with no item shown, the build's item is (the species as the Battle knows it: as
/// brought, the base species also after a Mega Evolution; `lookahead`'s `onemega` tests ours the
/// same way). A member that Mega Evolved counts once whatever its build holds. The item shown wins
/// over the build also while items may have changed hands (`items_may_move`, where the draws do not
/// exclude a build against it): a Mega Stone cannot be taken from a Pokemon that can use it, so
/// another item shown, or its item gone, means it brought none, and its own stone shown means it
/// did.
pub fn stone_holder(m: &MonState, g: &OppGuess) -> bool {
    if m.mega || m.form.map_or(false, |f| f.data().is_mega) {
        return true;
    }
    let Some(sp) = m.species.or(m.preview) else { return false };
    let own = |it: ItemId| it.data().mega_stone.iter().any(|(from, _)| *from == sp);
    match m.item {
        ItemState::Held(x) | ItemState::Gone(Some(x)) => own(x),
        ItemState::Gone(None) => false,
        ItemState::Unknown => g.item.map_or(false, own),
    }
}

/// The Mega Stone holders among world members `ms` of Battle `b` (`stone_holder`).
pub fn stone_holders(b: &Battle, ms: &[Member]) -> u8 {
    ms.iter().filter(|m| stone_holder(&b.sides[1].team[m.slot as usize % 6], &m.guess)).count() as u8
}

/// `theirmega` `w` (see the header): the weight of every world of `ws` whose three does not hold
/// exactly one Mega Stone holder (`World::holders`) multiplied by `w`, then every weight by one
/// factor so that they sum as before; with `w` 0 those worlds are left out. Nothing changes with
/// `w` 1 (or above, or not a number), when no world or every world holds exactly one, or when those
/// that do weigh nothing. The worlds it weighted (`World::theirmega`).
pub fn one_mega(ws: &mut Vec<World>, w: f64) -> usize {
    if !(w < 1.0) {
        return 0;
    }
    let w = w.max(0.0);
    let hit = ws.iter().filter(|x| x.holders != 1).count();
    if hit == 0 || hit == ws.len() {
        return 0;
    }
    let before: f64 = ws.iter().map(|x| x.weight).sum();
    let after: f64 = ws.iter().map(|x| if x.holders != 1 { x.weight * w } else { x.weight }).sum();
    if !(after > 0.0 && before > 0.0) {
        return 0;
    }
    let k = before / after;
    for x in ws.iter_mut() {
        let on = x.holders != 1;
        if on {
            x.weight *= w;
        }
        x.weight *= k;
        x.theirmega = Some(on);
    }
    if w == 0.0 {
        ws.retain(|x| x.theirmega != Some(true));
    }
    hit
}
