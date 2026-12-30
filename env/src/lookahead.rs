//! `lookahead`: a built-in Player that plays each of its legal actions against each action it
//! thinks the opponent may take, on an engine State built from its own Battle (`from_battle`),
//! samples the turn's outcomes with the engine's probabilities, scores each line by the rewards
//! along it and keeps the action whose worst replies are best. Every opposing Pokemon has a
//! complete build in every world (`complete`: four moves, an item, an ability, a nature and points,
//! none against its reveals): with `worlds` 1 the fill's (`complete::fill_build`: revealed moves,
//! the table's usage of the species, `placeholder_moves` from public species data); with `worlds` 2
//! or more the search runs in several guesses of the opponent's three and their builds (`worlds`),
//! drawn from a static build table (`sets::BuildTable`), matched by function (`movefix`) or made by
//! the fill when none agrees.
//!
//! - Position: per side, for each Pokemon not fainted, its HP fraction plus a standing value 10 x
//!   (share + (1 - share) x sqrt(HP fraction)); ours minus theirs; a won game +100, a lost one
//!   -100. Opposing Pokemon not yet shown stand at full HP (as the State has them).
//! - Reward of a turn: the change of the position over it. A line scores the sum of its rewards, a
//!   gain at turn t (1 for the first) times discount^(t-1), a loss in full; then, unless the game
//!   is over, less the one hit (`onehit`): the value our active would lose to the opposing active's
//!   strongest attack next turn (`players::estimate` on the line's last State, times its accuracy).
//! - Opponent: every choice its State offers (moves, Mega, switches). With one world, no switch to
//!   a Pokemon it has not shown, and its unseen brought Pokemon are the lowest unseen preview
//!   indices; with worlds, each world holds one possible three and the opponent switches only to
//!   those that have entered, unless nothing else is left (`unseen=1`: to any of the three). Why
//!   the default: with the built-in reward replies are judged by the worst ones, and an unseen
//!   full-HP switch-in in every world makes the player 3 to 4 points weaker against three built-in
//!   opponents; `unseen=1` remains for callers whose scoring weighs replies by likelihood.
//! - Ours: every legal action, a move and its Mega variant both when both are legal (the Mega one
//!   listed first, so it wins an exact tie); `megaonly`: at the first turn the Mega variants only.
//! - Rule masks (`rules=1` or single rules, `masks.rs`; off by default): at a turn request the
//!   actions they close are not searched and cannot be chosen (a fallback answer they close becomes
//!   max damage's best open action). Only the root is masked: our later turns and the opponent's
//!   choices in the search are not.
//! - Score of an action: the mean over its `replies` worst opponent actions of the mean over
//!   `samples` draws of the line's score (1 reply: maximin). Ties go to the lower action index.
//!   Draws share seeds across our actions (common random numbers).
//! - Deeper (`depth` 2 and up): the best `width` actions of the one-turn search, each against its
//!   `width` worst replies, are re-scored from each drawn position by a search one turn shorter
//!   with one draw per pair, which narrows the same way below; a line ends where we do not choose a
//!   turn (a faint).
//! - Replace: each replacement is scored by a search of `depth` - 1 turns (at least 1, one draw per
//!   pair) from where it leads; the replacement and the next turn both count as turn 1.
//! - Worlds (`worlds` N above 1, `worlds.rs`): at least one world per possible completion of their
//!   three (the Pokemon that have entered plus unseen preview members), max(N, completions) in all,
//!   the rest shared by the completions' weights (from `brings`, a file of bring rates by species;
//!   equal without one). In each world a build for each opposing Pokemon whose build is not given,
//!   from the builds that agree with all it revealed (moves, item, ability, Mega), in proportion to
//!   count and stratified over the worlds (each build's share of the worlds' weight follows its
//!   count share within about one world's weight; `worlds::Strata`), no item another of theirs
//!   holds, had or was drawn (when that leaves none, the drawn build's item is replaced by the
//!   fill's next choice: `clause=0|1`, default 1; with `clause=0` Item Clause is dropped instead);
//!   when none agrees with the revealed moves, those that agree by function (`movefix=0|1`, default
//!   1, `complete::match_moves`); species with no candidate get the fill's complete build
//!   (`complete::fill_build`). Every world's builds are checked (`complete::problems`: counted as
//!   `builds_incomplete`, asserted in debug builds); how each was made is counted (`builds_given`,
//!   `builds_exact`, `builds_matched`, `builds_generated`, `builds_topped`). The draws are a pure
//!   function of the Battle and its key (`Battle::key`, mixed with `seed`): a world keeps its
//!   builds through a battle until a reveal or check excludes one or an opposing Pokemon enters
//!   (the possible threes narrow and the draws are made over the worlds left). Action scores are
//!   the worlds' weighted mean; deeper search takes the best actions by that one-turn mean. The
//!   table: `builds` (a file) else the pool in use (the shipped one in a live Session); `recent=N`
//!   and `since=YYYY-MM-DD` keep only its N most recent teams or sightings, or those on or after a
//!   day (`teams::DateFilter`; with one world too, for the fill's prior). From a pool,
//!   `seenweight=W` (default 5, `SEENWEIGHT_DEFAULT`) adds the live sightings: per battle in a
//!   `pcsa-ladder` team's `brings`, W times each brought member's build shares
//!   (`sets::BuildTable::of_pool`); ignored with `builds`. `theirmega=W` (0..1, default 0.3
//!   `worlds::THEIRMEGA_DEFAULT`, 1: off): a world whose three does not hold exactly one Mega Stone
//!   holder (a member that Mega Evolved, or whose item shown, else whose build, is a Mega Stone of
//!   its species, as `onemega` tests ours) weighs W times as much, the worlds' weights renormalised
//!   to their sum; W = 0 leaves those worlds out, unless none would be left; nothing changes when
//!   no world, or every world, holds exactly one (`worlds::one_mega`). A weight, not a mask: in
//!   recorded ladder battles their real three held no holder or two in about one game in five. The
//!   default 0.3 was fitted on 121 recorded Reg M-D battles with all three of theirs seen: the
//!   three's probability as P(three) proportional to its bring weight x (P1 + W (1 - P1)), P1 its
//!   chance of exactly one holder from the build shares, gave the best log-likelihood at W = 0.45
//!   (95% interval 0.24 to 0.79, +4.0 over W = 1; flat within 1 nat from 0.30 to 0.65), and with
//!   the holders known from each battle's reviewed builds 0.26; 0.3 is within about 1 nat of the
//!   best in every variant fitted. W = 0 would have ruled out 11 of the 121 real threes. At team
//!   preview and in the turn search alike; not with `worlds` 1 (the single world, and team
//!   preview's fill per three, are unchanged). At team preview W acts only on the weighted mean:
//!   the worst term counts every world kept in full, whatever its weight (so W = 0, which removes
//!   them, is a different rule from a small W), and with `previewms` the lightest worlds are the
//!   first not built. Rule count `theirmega`; with W below 1 the notes' worlds carry `holders` and
//!   `theirmega`.
//! - Evidence checks (with worlds): builds are also excluded by what the battle showed without a
//!   reveal (`battle::facts`): `choice_lock` (two different moves in one stay: no Choice item) and
//!   `entry` (no entry announcement: not that ability or item), and the item effects
//!   (`battle::facts_items`) `leftovers`, `life_orb`, `rocky_helmet`, `berry` (no Sitrus Berry
//!   eaten at half HP or less) and `sash` (no Focus Sash row on a one-hit KO from full HP) (no row
//!   where the engine writes one: not that item). `checks=0|1` switches all, each by its name
//!   `=0|1`; default as `worlds::Checks`. A fact that would leave a Pokemon no candidate is dropped
//!   and named in the notes (`dropped`) and counted (`facts_dropped`). `speed=0|1`: turn order
//!   against speed (`battle::speed`); `speedfix=0|1`: when every build passing the other checks
//!   fails it, the build drawn gets the nearest nature and Speed points that fit (`speedfix`, notes
//!   `repaired`), else the speed facts are dropped. Also `speed_one=0|1` (one-sided turn orders:
//!   ours stopped before acting), `scarf=0|1` (the repair may give a Choice Scarf before dropping
//!   the facts), `speedhp=0|1` (freed points to HP), `damage=0|1` (damage facts down-weight builds
//!   that cannot explain a hit, `worlds::Strata`) and `damage_hard=0|1` (exclude them instead);
//!   rule counts `damage` and `speed_item`.
//! - Search notes: `analyse` returns every world's guess, replies, one-turn matrix and scores;
//!   after a decision `search_notes` gives them as JSON (a live reply's `notes.search`,
//!   contracts/LIVE.md), with what the table was made from (`table`) and, with worlds, each
//!   opposing Pokemon's item shares across the worlds next to the table's (`item_shares`).
//! - Team preview: the three with the best worst-case matchup (`players::matchup`) over the six
//!   shown, the one with the best worst case leading. `onemega=1`: only threes with exactly one
//!   Mega Stone holder (our set's item is a Mega Stone of its species) are compared, when our team
//!   has one and such a three exists; `lead=a+b`: the first listed species among the three leads,
//!   the three unchanged. Both also adjust max damage's picks when no opposing preview is shown
//!   (not with fewer than three of ours). With a scorer (and `previewscorer` 1, the default) the
//!   scorer chooses instead (contracts/SCORER.md section 2.2, `scored_preview`): our options are
//!   every three `onemega` allows, each with each member as lead (`lead=` keeps only its species'
//!   lead in the threes holding it); their worlds every possible three (`worlds::completions`,
//!   weighted by `brings`) with builds as the turn search draws them (`theirmega` weighting those
//!   that do not hold exactly one Mega Stone holder, by default 0.3; W = 0 leaving them out: a
//!   world kept in the list still counts in full in the worst term, so W above 0 acts on the mean
//!   only), each with each member as lead at a third of the three's weight, heaviest first. Two
//!   rules then cut those (world, lead) entries, at team preview only (once the battle starts their
//!   lead is seen): first `theirlead=a+b` (default `grimmsnarl+ninetales+ninetalesalola`, `none`
//!   off): when one of their six (as shown at preview) is listed, only the entries led by a listed
//!   species present are kept (any of them when several are); then `previewmega` (0|1, default 1):
//!   the entries whose three holds no Mega Stone holder (`worlds::stone_holder`, as `theirmega`
//!   counts them) are left out, two or more stay (`theirmega` weights them). Either rule changes
//!   nothing where it would leave no entry, or only entries of weight 0. The weights left are not
//!   renormalised (the weighted mean divides by their sum; the worst term sees only the entries
//!   kept). Rule counts `theirlead` and `previewmega`; with a rule on, the notes give what it
//!   removed. One position per (option, world): our Battle at our first turn request
//!   (`scorer::turn_one`), all in one call (`Batch::preview`); an option's score `blend` x its
//!   weighted mean value + (1 - `blend`) x its worst; the best wins, an exact tie going to the
//!   matchup preview's pick. `previewms` (default 5000, 0 none): past it while building, no further
//!   world is added. `previewdraws` N (default 1; with `worlds` 2 or more): N independent draws of
//!   their worlds' builds, each at 1/N of its weight (the turn search is not affected; with
//!   `worlds` 1 the fill is fixed, so one). A failed call or nothing built: the matchup preview,
//!   counted (`preview_fallback`).
//! - Scorer (`with_scorer`, contracts/SCORER.md, `scorer.rs`): a caller's scorer in place of the
//!   reward, depth 1: per world the earlier requests of ours it wants (re-observed with the world's
//!   builds), its root and every (our action, their choice, draw) line, pending replacements played
//!   on to our next turn request (ours: the best; theirs: the blend with equal odds), in one call;
//!   each world's root odds mapped onto its choices; an action's score in a world `blend` x its
//!   odds-weighted values + (1 - `blend`) x its worst; `discount`, `onehit`, `replies` and `width`
//!   unused (`discount` and `onehit` used with `rewardmix` above 0), `samples` 1 unless given,
//!   depth 1 unless given. `rewardmix` W (0..1, default 0.1, `REWARDMIX_DEFAULT`; 0: off, the
//!   scorer's values alone): each line end's value v, once asked, becomes (1 - W) x v + W x f(R), R
//!   its line's built-in reward from the root (the counted changes of `position` turn by turn, less
//!   the leaf's `one_hit`), f(R) = mid + half x tanh(R / `rewardscale`) (default 11) on the
//!   scorer's scale; finished games keep their end values; the blends, the worst term, the pruning
//!   and the backup act on the mixed values (`Mix`). Depth 2..=4 (`MAX_SCORER_DEPTH`; 5 refused):
//!   the leaves that are positions of ours searched one turn further the same way, one call per
//!   level, every position's own odds onto its choices; depth 2 unpruned; from depth 3 the best
//!   `rootkeep` root actions by their depth-1 score, with `rootmargin` also those within it of the
//!   best (at most `rootmax`; only they can be chosen), at every expanded position the opponent's
//!   likeliest choices up to `mass` (at most `keeptheirs`) plus per kept action its worst reply by
//!   the built-in position one step ahead (`share`), below the root our best `keepours` actions by
//!   the scorer's odds of ours (else by the built-in one-step worst case); values backed up as the
//!   blend over kept replies and the best kept action (below the root the blend `innerblend`,
//!   default `blend`); `budget_ms` (default 7000, 0 none) stops searching deeper when spent
//!   (deterministic only with 0). Our requests are stored per battle for the history (`record`;
//!   only when the scorer wants one).
//! - No State (a replace request before its rows with nobody left, ...): max damage decides.
//! - Defaults: depth 2, width 3, five worlds (at least one per completion; `sets=` or `oracle=1`
//!   without `worlds`: one world), `unseen` 0.

use crate::batch::{battle_options, choice_of, each_turn_action};
use crate::from_battle::{state_from_battle, OppGuess};
use crate::sets::BuildTable;
use crate::teams::mix;
use crate::scorer::Scorer;
use crate::worlds::{Member, Rates, World, EXCLUSIONS};
use battle::json::Json;
use battle::{legal, Battle, MonState, ReqKind, Side, Who};
use std::cell::Cell;
use std::time::Instant;
use cg_engine::sim::data::*;
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{Mon, State, Winner, SINGLES_TEAM as TEAM};
use cg_engine::sim::{Choice, Kind, MonSpec};
use players::estimate::{estimate, Estimator};
use players::fired::Fired;
use players::matchup::{matchup, HeuristicParams};
use players::max_damage::single;
use players::view::{Fighter, FieldView};
use players::{MaxDamagePlayer, Player, Rng};
use std::sync::{Arc, OnceLock};

mod playouts;

/// Deepest search `depth` allows (width 3 at depth 5 already takes about a second per decision).
pub const MAX_DEPTH: u8 = 6;
/// Most worlds `worlds` allows.
pub const MAX_WORLDS: u8 = 64;
/// A Pokemon's standing value at full HP.
pub const STAND: f64 = 10.0;
/// The value of a won game (a lost one is its negative).
pub const WIN: f64 = 100.0;

/// Options, from the name: `lookahead`, optionally followed by `@key=value,...`; see
/// `Config::check`. The default is depth 2 with five worlds; `builtin::lookahead_config` resolves
/// `sets=` and `oracle=1` to one world unless `worlds` is given.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// turns searched, 1..=MAX_DEPTH (default 2)
    pub depth: u8,
    /// actions, and replies of each, searched deeper, 1..=11
    pub width: u8,
    /// draws per (our action, opponent action) pair
    pub samples: u8,
    /// opponent actions averaged per action, worst first (1: maximin)
    pub replies: u8,
    /// mixed into every draw's seed
    pub seed: u64,
    /// the placeholders the fill (`complete::fill_build`) tries after the species' moves in the
    /// table: 1 a STAB placeholder per type, 2 also one coverage placeholder; the fill completes
    /// four moves either way
    pub fill: u8,
    /// part of the standing value lost only at the faint, 0..=1 (1: flat)
    pub share: f64,
    /// factor per turn on gains, 0 < discount <= 1
    pub discount: f64,
    /// a line's end takes the opposing active's strongest hit on ours
    pub onehit: bool,
    /// worlds searched, 1..=MAX_WORLDS (1: the single fill; default 5; at least one per possible
    /// three)
    pub worlds: u8,
    /// a builds file (`sets::BuildTable::from_json`) for `worlds`
    pub builds: Option<String>,
    /// a bring rates file (`worlds::Rates::from_json`) weighting the possible threes
    pub brings: Option<String>,
    /// a leads file (`worlds::Leads`) for `worlds`: the item odds of the Pokemon that led (None:
    /// off)
    pub leads: Option<String>,
    /// at the first turn, with Mega Evolution offered, only the Mega variants of the moves
    pub megaonly: bool,
    /// with worlds, the opponent in the search may switch to any member of its world (default 0:
    /// only to those that have entered, unless nothing else is left)
    pub unseen: bool,
    /// team preview: the three bring exactly one Mega Stone holder when our team has one and such a
    /// three exists
    pub onemega: bool,
    /// team preview: the first of these species among the three chosen leads (the three are
    /// unchanged)
    pub lead: Vec<SpeciesId>,
    /// team preview with a scorer, their side: when one of their six is among these species, their
    /// worlds keep only the entries led by one of those present (empty: off, `theirlead=none`;
    /// default `THEIRLEAD_DEFAULT`)
    pub theirlead: Vec<SpeciesId>,
    /// team preview with a scorer, their side: their worlds whose three
    /// holds no Mega Stone holder are left out (default true)
    pub previewmega: bool,
    /// rule masks on our actions at the root (`masks.rs`; all off by default)
    pub rules: crate::masks::Rules,
    /// with a scorer: the share of an action's score taken from its odds-weighted values (the rest:
    /// its worst value), 0..=1 (default 0.8)
    pub blend: f64,
    /// with a scorer at depth 2 and up: the blend of the values backed up below the root (from the
    /// second turn on: each position of ours searched further, and the opponent's replacements
    /// inside its lines), 0..=1; None (default): `blend`. The root keeps `blend`
    /// (contracts/SCORER.md section 2.1 step 6)
    pub innerblend: Option<f64>,
    /// with a scorer: the share W, 0..=1, of the built-in reward in each line end's value, (1 - W)
    /// x the scorer's value + W x f(R), R the line's built-in reward from the root (`share`,
    /// `discount`, `onehit`) and f(R) = mid + half x tanh(R / `rewardscale`) on the scorer's scale;
    /// default 0.1 (`REWARDMIX_DEFAULT`); 0: the scorer's value alone; 1: the built-in reward
    /// alone, on the scorer's tree (contracts/SCORER.md section 2.1 step 6)
    pub rewardmix: f64,
    /// with a scorer and `rewardmix` above 0: the built-in reward that maps to tanh(1) of the
    /// scorer's half range, above 0 to 1000 (default 11: one full Pokemon's value, `mon_value(1,
    /// share)`)
    pub rewardscale: f64,
    /// with a scorer: the environment's order, for our replace requests inside a line (`between`):
    /// false (default) the live order, a replace request before the rows of its turn; true the rows
    /// first
    pub rowsfirst: bool,
    /// with a scorer at depth 3 and up: root actions searched deeper, the best by their depth-1
    /// score, 1..=11 (default 3)
    pub rootkeep: u8,
    /// with a scorer where the root is pruned: besides the best `rootkeep`, every root action whose
    /// depth-1 score is within this of the best one's (on the scorer's scale) is searched deeper
    /// too, ... (default 0: none)
    pub rootmargin: f64,
    /// ... the best first, until this many root actions are kept in all (never fewer than
    /// `rootkeep`), 1..=11 (default 6)
    pub rootmax: u8,
    /// with a scorer at depth 3 and up: the opponent's choices kept per searched position, by its
    /// odds, at most this many, 1..=14 (default 3) ...
    pub keeptheirs: u8,
    /// ... until their odds reach this share, above 0 to 1 (default 0.9)
    pub mass: f64,
    /// with a scorer at depth 3 and up: our actions kept per searched position below the root, by
    /// our odds there, 1..=11 (default 2)
    pub keepours: u8,
    /// with a scorer: after each call, past this many milliseconds since the decision began no
    /// further turn is searched (0: no limit; default 7000, for live play: pass a smaller one for
    /// simulation)
    pub budget_ms: u64,
    /// with a scorer: team preview by the scorer (section "Team preview" of the header; default 1);
    /// 0: the matchup preview, as without a scorer
    pub previewscorer: bool,
    /// with a scorer at team preview: past this many milliseconds building the positions, no
    /// further world is added (0: no limit; default 5000)
    pub previewms: u64,
    /// with a scorer and `worlds` 2 or more, at team preview: independent build draws of their
    /// worlds, each at 1/N of its weight (default 1); the turn search is not affected
    pub previewdraws: u8,
    /// the build table's date filter (`recent`, `since`; `teams::DateFilter`): only the most recent
    /// teams or sightings of the builds file, the pool in use or the shipped pool
    pub filter: crate::teams::DateFilter,
    /// the weight of a live sighting in the table drawn from the pool in use (or the shipped pool):
    /// each `pcsa-ladder` team adds, per battle in its `brings`, this many times each brought
    /// member's build shares on top of the team's own count (`sets::BuildTable::of_pool`; default
    /// 5, `SEENWEIGHT_DEFAULT`; 0: none). Ignored with `builds` (the file is the table)
    pub seenweight: f64,
    /// `teammates` W (0..100, default 0: off): per battle, a ladder or op.gg team's counts for a
    /// member times 1 + W x the species of the team other than the member's own in the opponent's
    /// preview (`sets::Weigh::teammates`); the table is then made per battle from the pool (ignored
    /// with `builds`)
    pub teammates: f64,
    /// `decay` D in days (0..1000, default 10, `DECAY_DEFAULT`; 0: off): per battle, a dated team's own count and each
    /// of its live sightings times exp(-age / D), ages from today's date (UTC)
    /// (`sets::Weigh::decay`; ignored with `builds`)
    pub decay: f64,
    /// `seencap` C (0..1000, default 3, `SEENCAP_DEFAULT`; 0: no cap): per battle, a ladder team's
    /// member counts at most its C largest live sightings (with `decay` its C most recent), so one
    /// team met often cannot carry a build (`sets::Weigh::seencap`; ignored with `builds`)
    pub seencap: u32,
    /// `opggweight` (0..100; default None: each team's own `weight`, op.gg's 3): the own count of a
    /// non-ladder team that gives a weight (`sets::Weigh::opgg`; ignored with `builds`)
    pub opggweight: Option<f64>,
    /// `backoff` L (0..1; default None: off): the table made per battle and backed off to the parts
    /// of its builds (`sets::BuildTable::backoff`): each build at L times its share, plus builds
    /// with one part changed (item, ability or a move) at 1 - L (ignored with `builds`)
    pub backoff: Option<f64>,
    /// with `backoff`: K above 0 makes L per species, its builds' total weight N in teams over N +
    /// K
    pub backoffk: f64,
    /// `ladderweight` (0..100; default None: 1): the own count of a `pcsa-ladder` team
    /// (`sets::Weigh::ladder`; ignored with `builds`)
    pub ladderweight: Option<f64>,
    /// `plainweight` (0..100; default None: `sets::PLAIN_WEIGHT`, 0.1): the own count of a team that gives no weight and is
    /// not a ladder team, CG's original pool (`sets::Weigh::plain`; ignored with `builds`)
    pub plainweight: Option<f64>,
    /// `guessweight` (0..1; default None: 1): the factor on the counts of a ladder team's member whose
    /// item no battle showed (`sets::Weigh::guess`; ignored with `builds`)
    pub guessweight: Option<f64>,
    /// with a scorer at team preview: section 2.2's pick, then our options played out against their
    /// worlds by the scorer as the policy of both sides, successive halving within `previewms`
    /// (contracts/SCORER.md section 2.3; `playouts.rs`); default 0, section 2.2's preview alone
    pub previewplayouts: bool,
    /// with `previewplayouts`: turns a playout plays before it is cut and takes the scorer's value
    /// of its position, 1..=200 (default 40)
    pub previewturns: u16,
    /// with a scorer: threads building the positions of the turn search (the worlds side by side),
    /// 1..=64; 0 (the default) `CG_LOOKAHEAD_THREADS` when set, else the machine's threads less
    /// one, at most 8 (`default_threads`)
    pub threads: u8,
    /// with a scorer: a position reached again in a world within one call of a decision (the same
    /// line of `between` positions and parent) is asked once, its subtree shared (default 0,
    /// opt-in: for scorers that read only the arrays and the batch's invariants; the scores are the
    /// same either way)
    pub cache: bool,
    /// with a scorer, at every pruned position: every switch of the opponent is kept besides the
    /// replies `keeptheirs` and `mass` keep (default 0, pruned as moves are; 1: kept, about 2.8
    /// times the positions at depth 3 with a typical live configuration, 1.8 to 5 times per
    /// decision)
    pub keepswitches: bool,
    /// with a scorer, at pruned positions below the root: our switches are kept besides our
    /// `keepours` best actions (default 0)
    pub keepourswitches: bool,
    /// with a scorer: the memory a decision's turn search may take, in MiB (contracts/SCORER.md
    /// section 2.1 step 10): its positions, arrays, kept leaves and the scorer's share per
    /// position, estimated before each call and checked while a level is built; a level that would
    /// not fit is pruned (depth 2's level
    /// 2) or dropped, a first call that would not fit leaves out its lowest-weight worlds. 0: no
    ///    limit; default
    /// `default_memory_mb` (`CG_LOOKAHEAD_MEMORY_MB` when set, else 4096)
    pub memory_mb: u32,
    /// the option keys the name gave
    pub given: Vec<String>,
    /// evidence checks used with worlds, and the rules `movefix`, `clause` and `theirmega`
    /// (`worlds::Checks`)
    pub checks: crate::worlds::Checks,
}

impl Default for Config {
    fn default() -> Self {
        Config { depth: 2, width: 3, samples: 4, replies: 2, seed: 0, fill: 2, share: 0.25, discount: 0.9, onehit: true, worlds: 5, builds: None, brings: None, leads: None, megaonly: false, unseen: false, onemega: false, lead: Vec::new(), theirlead: THEIRLEAD_DEFAULT.to_vec(), previewmega: true, rules: crate::masks::Rules::default(), blend: 0.8, innerblend: None, rewardmix: REWARDMIX_DEFAULT, rewardscale: 11.0, rowsfirst: false, rootkeep: 3, rootmargin: 0.0, rootmax: 6, keeptheirs: 3, mass: 0.9, keepours: 2, budget_ms: 7000, previewscorer: true, previewms: 5000, previewdraws: 1, previewplayouts: false, previewturns: 40, filter: crate::teams::DateFilter::default(), seenweight: SEENWEIGHT_DEFAULT, teammates: 0.0, decay: DECAY_DEFAULT, seencap: SEENCAP_DEFAULT, opggweight: None, backoff: None, backoffk: 0.0, ladderweight: None, plainweight: None, guessweight: None, threads: 0, cache: false, keepswitches: false, keepourswitches: false, memory_mb: default_memory_mb(), given: Vec::new(), checks: crate::worlds::Checks::default() }
    }
}

/// `seenweight`'s default: one live sighting counts as 5 pool sets (the source order is live
/// sightings 5, op.gg 3, the plain pool 1).
pub const SEENWEIGHT_DEFAULT: f64 = 5.0;

/// `decay`'s default in days: a team or sighting 3 days old counts 74%, 10 days old 37%, a month old
/// 5%; 0 turns the recency weighting off.
pub const DECAY_DEFAULT: f64 = 10.0;

/// `seencap`'s default: a ladder team's member counts at most 3 live sightings; 0 removes the cap.
pub const SEENCAP_DEFAULT: u32 = 3;

/// `rewardmix`'s default: 10% of each line end's value from the built-in reward.
pub const REWARDMIX_DEFAULT: f64 = 0.1;

/// The default of `Config::theirlead` (`lookahead` option `theirlead`): Grimmsnarl and both
/// Ninetales forms are taken to lead whenever they are in their six.
pub const THEIRLEAD_DEFAULT: [SpeciesId; 3] = [species::GRIMMSNARL, species::NINETALES, species::NINETALESALOLA];

/// The options `Config::check` reads.
pub const OPTIONS: &str = "depth 1..6 (1..4 with a scorer), width 1..11, samples 1..16, replies 1..11, seed, fill 1..2, share 0..1, discount above 0 to 1, onehit 0|1, worlds 1..64, builds=FILE, brings=FILE and leads=FILE (with worlds 2 or more), recent 1..100000000, since=YYYY-MM-DD, seenweight 0..1000, teammates 0..100, decay 0..1000, seencap 0..1000, opggweight 0..100, megaonly 0|1, unseen 0|1, onemega 0|1, theirmega 0..1, lead=SPECIES[+SPECIES...], theirlead=SPECIES[+SPECIES...]|none, previewmega 0|1, checks 0|1, choice_lock 0|1, entry 0|1, leftovers 0|1, life_orb 0|1, rocky_helmet 0|1, berry 0|1, sash 0|1, speed 0|1, speedfix 0|1, speed_one 0|1, scarf 0|1, speedhp 0|1, damage 0|1, damage_hard 0|1, archetype 0|1, likelihood 0|1, cover 0..1, coverfloor 0..1, choices 0..10, choicebeta 0..1000, backoff 0..1, backoffk 0..1000000, ladderweight 0..100, plainweight 0..100, guessweight 0..1, movefix 0|1, clause 0|1, blend 0..1, innerblend 0..1, rewardmix 0..1, rewardscale above 0 to 1000, rowsfirst 0|1, rootkeep 1..11, rootmargin 0..1000, rootmax 1..11, keeptheirs 1..14, mass above 0 to 1, keepours 1..11, budget_ms 0..3600000, previewscorer 0|1, previewms 0..3600000, previewdraws 1..8, previewplayouts 0|1, previewturns 1..200, threads 1..64, cache 0|1, keepswitches 0|1, keepourswitches 0|1 and memory_mb 0..1048576 (with a scorer); and sets, oracle";

/// Deepest search with a scorer.
pub const MAX_SCORER_DEPTH: u8 = 4;

/// The default of `memory_mb` when `CG_LOOKAHEAD_MEMORY_MB` is not set: the search's estimate (an
/// external transformer policy counted at the binding's 160 KiB a position, above the most
/// measured) stays under it, so with the process itself (Python, torch, the network: about 1.5 GB)
/// a decision stays under 6 GB.
pub const DEFAULT_MEMORY_MB: u32 = 4096;
/// The largest `memory_mb` (1 TiB).
pub const MAX_MEMORY_MB: u32 = 1 << 20;

/// The default of `memory_mb`: the environment variable `CG_LOOKAHEAD_MEMORY_MB`
/// (0..=`MAX_MEMORY_MB`, 0: no limit) when it is set, else `DEFAULT_MEMORY_MB`. A value that is not
/// a number 0..=`MAX_MEMORY_MB` is ignored with a warning on stderr (once per process).
pub fn default_memory_mb() -> u32 {
    let Ok(v) = std::env::var("CG_LOOKAHEAD_MEMORY_MB") else { return DEFAULT_MEMORY_MB };
    match v.trim().parse::<u32>().ok().filter(|m| *m <= MAX_MEMORY_MB) {
        Some(m) => m,
        None => {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| eprintln!("champions_gym: CG_LOOKAHEAD_MEMORY_MB={:?} is not a number of MiB 0..{}: memory_mb defaults to {}", v, MAX_MEMORY_MB, DEFAULT_MEMORY_MB));
            DEFAULT_MEMORY_MB
        }
    }
}

impl Config {
    /// The options a built-in name stands for; None when it is not a lookahead name or an option is
    /// bad.
    pub fn parse(name: &str) -> Option<Config> {
        Config::check(name).ok()
    }

    /// `parse` with the reason a name is refused. Options: `depth`, `width`, `samples`, `replies`,
    /// `seed`, `fill`, `share`, `discount`, `onehit`, `worlds`, `builds` and `brings` (file paths
    /// without commas, read here), `recent` and `since` (the table's date filter; a builds file it
    /// leaves empty is refused), `seenweight` (live sightings in the pool's table, 0..1000; ignored
    /// with `builds`), `teammates`, `decay` and `opggweight` (the table weighed per battle,
    /// `sets::Weigh`; ignored with `builds`), `megaonly`, `unseen`, `onemega`, `theirmega` (0..1,
    /// `worlds::Checks::theirmega`), `lead` (species ids joined by `+`), `theirlead` (species ids
    /// joined by `+`, or `none`) and `previewmega` (0|1; both team preview's rules on their
    /// worlds); `checks` (every evidence check), then `choice_lock`, `entry`, `leftovers`,
    /// `life_orb`, `rocky_helmet`, `berry`, `sash`, `speed`, `speedfix`, `speed_one`, `scarf`,
    /// `speedhp` and `damage` (each, whatever their order); `movefix`, `clause`, `damage_hard`,
    /// `archetype` and `likelihood` (not touched by `checks`); with a scorer `blend`, `innerblend`,
    /// `rewardmix`, `rewardscale`, `rowsfirst`, `rootkeep`, `rootmargin`, `rootmax`, `keeptheirs`,
    /// `mass`, `keepours`, `budget_ms`, `previewscorer`, `previewms`, `previewdraws`,
    /// `previewplayouts`, `previewturns`, `threads`, `cache`, `keepswitches`, `keepourswitches` and
    /// `memory_mb`; the rule masks (`masks::KEYS`, `masks::Rules::from_options`).
    pub fn check(name: &str) -> Result<Config, String> {
        let (head, opts) = match name.split_once('@') {
            Some((h, o)) => (h, o),
            None => (name, ""),
        };
        if head != "lookahead" {
            return Err(format!("{:?} is not a lookahead name", name));
        }
        let mut c = Config::default();
        let mut masks: Vec<(&str, &str)> = Vec::new();
        let (mut all, mut each): (Option<bool>, [Option<bool>; 13]) = (None, [None; 13]);
        let (mut movefix, mut clause, mut damage_hard): (Option<bool>, Option<bool>, Option<bool>) = (None, None, None);
        let (mut archetype, mut likelihood): (Option<bool>, Option<bool>) = (None, None);
        let (mut cover, mut coverfloor, mut choices, mut choicebeta): (Option<f64>, Option<f64>, Option<f64>, Option<f64>) = (None, None, None, None);
        let mut theirmega: Option<f64> = None;
        let (mut recent, mut since): (Option<usize>, Option<String>) = (None, None);
        for kv in opts.split(',').filter(|s| !s.trim().is_empty()) {
            let (k, v) = kv.split_once('=').map(|(k, v)| (k.trim(), v.trim())).ok_or_else(|| format!("lookahead option {:?}: need key=value", kv))?;
            let bad = |want: &str| format!("lookahead option {}={}: need {}", k, v, want);
            let int = |lo: u64, hi: u64| v.parse::<u64>().ok().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| bad(&format!("a whole number {}..{}", lo, hi)));
            let real = |ok: &dyn Fn(f64) -> bool, want: &str| v.parse::<f64>().ok().filter(|x| x.is_finite() && ok(*x)).ok_or_else(|| bad(want));
            match k {
                "depth" => c.depth = int(1, MAX_DEPTH as u64)? as u8,
                "width" => c.width = int(1, 11)? as u8,
                "samples" => c.samples = int(1, 16)? as u8,
                "replies" => c.replies = int(1, 11)? as u8,
                "seed" => c.seed = int(0, u64::MAX)?,
                "fill" => c.fill = int(1, 2)? as u8,
                "share" => c.share = real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?,
                "discount" => c.discount = real(&|x| x > 0.0 && x <= 1.0, "a number above 0, at most 1")?,
                "onehit" => c.onehit = int(0, 1)? == 1,
                "worlds" => c.worlds = int(1, MAX_WORLDS as u64)? as u8,
                "megaonly" => c.megaonly = int(0, 1)? == 1,
                "unseen" => c.unseen = int(0, 1)? == 1,
                "onemega" => c.onemega = int(0, 1)? == 1,
                "theirmega" => theirmega = Some(real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?),
                "blend" => c.blend = real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?,
                "innerblend" => c.innerblend = Some(real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?),
                "rewardmix" => c.rewardmix = real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?,
                "rewardscale" => c.rewardscale = real(&|x| x > 0.0 && x <= 1000.0, "a number above 0 to 1000")?,
                "checks" => all = Some(int(0, 1)? == 1),
                "choice_lock" => each[0] = Some(int(0, 1)? == 1),
                "entry" => each[1] = Some(int(0, 1)? == 1),
                "leftovers" => each[2] = Some(int(0, 1)? == 1),
                "life_orb" => each[3] = Some(int(0, 1)? == 1),
                "rocky_helmet" => each[4] = Some(int(0, 1)? == 1),
                "speed" => each[5] = Some(int(0, 1)? == 1),
                "speedfix" => each[6] = Some(int(0, 1)? == 1),
                "berry" => each[7] = Some(int(0, 1)? == 1),
                "sash" => each[8] = Some(int(0, 1)? == 1),
                "speed_one" => each[9] = Some(int(0, 1)? == 1),
                "scarf" => each[10] = Some(int(0, 1)? == 1),
                "speedhp" => each[11] = Some(int(0, 1)? == 1),
                "damage" => each[12] = Some(int(0, 1)? == 1),
                "damage_hard" => damage_hard = Some(int(0, 1)? == 1),
                "archetype" => archetype = Some(int(0, 1)? == 1),
                "likelihood" => likelihood = Some(int(0, 1)? == 1),
                "cover" => cover = Some(real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?),
                "coverfloor" => coverfloor = Some(real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?),
                "choices" => choices = Some(real(&|x| (0.0..=10.0).contains(&x), "a number 0..10")?),
                "choicebeta" => choicebeta = Some(real(&|x| (0.0..=1000.0).contains(&x), "a number 0..1000")?),
                "backoff" => c.backoff = Some(real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?),
                "backoffk" => c.backoffk = real(&|x| (0.0..=1_000_000.0).contains(&x), "a number 0..1000000")?,
                "ladderweight" => c.ladderweight = Some(real(&|x| (0.0..=100.0).contains(&x), "a number 0..100")?),
                "plainweight" => c.plainweight = Some(real(&|x| (0.0..=100.0).contains(&x), "a number 0..100")?),
                "guessweight" => c.guessweight = Some(real(&|x| (0.0..=1.0).contains(&x), "a number 0..1")?),
                "movefix" => movefix = Some(int(0, 1)? == 1),
                "clause" => clause = Some(int(0, 1)? == 1),
                "rowsfirst" => c.rowsfirst = int(0, 1)? == 1,
                "rootkeep" => c.rootkeep = int(1, 11)? as u8,
                "rootmargin" => c.rootmargin = real(&|x| (0.0..=1000.0).contains(&x), "a number 0..1000")?,
                "rootmax" => c.rootmax = int(1, 11)? as u8,
                "keeptheirs" => c.keeptheirs = int(1, 14)? as u8,
                "keepours" => c.keepours = int(1, 11)? as u8,
                "mass" => c.mass = real(&|x| x > 0.0 && x <= 1.0, "a number above 0, at most 1")?,
                "budget_ms" => c.budget_ms = int(0, 3_600_000)?,
                "previewscorer" => c.previewscorer = int(0, 1)? == 1,
                "previewms" => c.previewms = int(0, 3_600_000)?,
                "previewdraws" => c.previewdraws = int(1, 8)? as u8,
                "recent" => recent = Some(int(1, 100_000_000)? as usize),
                "seenweight" => c.seenweight = real(&|x| (0.0..=1000.0).contains(&x), "a number 0..1000")?,
                "teammates" => c.teammates = real(&|x| (0.0..=100.0).contains(&x), "a number 0..100")?,
                "decay" => c.decay = real(&|x| (0.0..=1000.0).contains(&x), "a number of days 0..1000")?,
                "seencap" => c.seencap = int(0, 1000)? as u32,
                "opggweight" => c.opggweight = Some(real(&|x| (0.0..=100.0).contains(&x), "a number 0..100")?),
                "since" => {
                    crate::teams::DateFilter::new(None, Some(v)).map_err(|_| bad("a day YYYY-MM-DD"))?;
                    since = Some(v.to_string());
                }
                "previewplayouts" => c.previewplayouts = int(0, 1)? == 1,
                "previewturns" => c.previewturns = int(1, 200)? as u16,
                "threads" => c.threads = int(1, 64)? as u8,
                "cache" => c.cache = int(0, 1)? == 1,
                "keepswitches" => c.keepswitches = int(0, 1)? == 1,
                "keepourswitches" => c.keepourswitches = int(0, 1)? == 1,
                "memory_mb" => c.memory_mb = int(0, MAX_MEMORY_MB as u64)? as u32,
                "lead" => {
                    let ids: Option<Vec<SpeciesId>> = v.split('+').map(|x| SpeciesId::from_id(x.trim())).collect();
                    c.lead = ids.filter(|l| !l.is_empty()).ok_or_else(|| bad("species ids joined by +"))?;
                }
                "theirlead" => {
                    if v == "none" {
                        c.theirlead = Vec::new();
                    } else {
                        let ids: Option<Vec<SpeciesId>> = v.split('+').map(|x| SpeciesId::from_id(x.trim())).collect();
                        c.theirlead = ids.filter(|l| !l.is_empty()).ok_or_else(|| bad("species ids joined by +, or none"))?;
                    }
                }
                "previewmega" => c.previewmega = int(0, 1)? == 1,
                "builds" => {
                    if v.is_empty() {
                        return Err(bad("a file path"));
                    }
                    c.builds = Some(v.to_string());
                }
                "brings" => {
                    if v.is_empty() {
                        return Err(bad("a file path"));
                    }
                    crate::worlds::rates_file(v).map_err(|e| format!("lookahead option brings: {}", e))?;
                    c.brings = Some(v.to_string());
                }
                "leads" => {
                    if v.is_empty() {
                        return Err(bad("a file path"));
                    }
                    crate::worlds::leads_file(v).map_err(|e| format!("lookahead option leads: {}", e))?;
                    c.leads = Some(v.to_string());
                }
                k if crate::masks::KEYS.contains(&k) => masks.push((k, v)),
                _ => return Err(format!("lookahead has no option {:?} ({}; {})", k, OPTIONS, crate::masks::OPTIONS)),
            }
            c.given.push(k.to_string());
        }
        c.rules = crate::masks::Rules::from_options(&masks)?;
        c.filter = crate::teams::DateFilter::new(recent, since.as_deref())?;
        if let Some(path) = &c.builds {
            crate::sets::builds_file_filtered(path, &c.filter).map_err(|e| format!("lookahead option builds: {}", e))?;
        }
        let d = crate::worlds::Checks::default();
        c.checks = crate::worlds::Checks {
            choice_lock: each[0].or(all).unwrap_or(d.choice_lock),
            entry: each[1].or(all).unwrap_or(d.entry),
            leftovers: each[2].or(all).unwrap_or(d.leftovers),
            life_orb: each[3].or(all).unwrap_or(d.life_orb),
            rocky_helmet: each[4].or(all).unwrap_or(d.rocky_helmet),
            speed: each[5].or(all).unwrap_or(d.speed),
            speedfix: each[6].or(all).unwrap_or(d.speedfix),
            berry: each[7].or(all).unwrap_or(d.berry),
            sash: each[8].or(all).unwrap_or(d.sash),
            movefix: movefix.unwrap_or(d.movefix),
            clause: clause.unwrap_or(d.clause),
            speed_one: each[9].or(all).unwrap_or(d.speed_one),
            scarf: each[10].or(all).unwrap_or(d.scarf),
            speedhp: each[11].or(all).unwrap_or(d.speedhp),
            damage: each[12].or(all).unwrap_or(d.damage),
            damage_hard: damage_hard.unwrap_or(d.damage_hard),
            theirmega: theirmega.unwrap_or(d.theirmega),
            archetype: archetype.unwrap_or(d.archetype),
            likelihood: likelihood.unwrap_or(d.likelihood),
            cover: cover.unwrap_or(d.cover),
            coverfloor: coverfloor.unwrap_or(d.coverfloor),
            choices: choices.unwrap_or(d.choices),
            choicebeta: choicebeta.unwrap_or(d.choicebeta),
        };
        for (name, given) in [("builds", c.builds.is_some()), ("brings", c.brings.is_some()), ("leads", c.leads.is_some())] {
            if given && c.worlds < 2 {
                return Err(format!("lookahead option {}: needs worlds=2 or more (worlds=1 is the single fixed fill)", name));
            }
        }
        Ok(c)
    }
}

/// What one Pokemon not fainted at HP fraction `h` is worth: `h` plus its standing value.
pub fn mon_value(h: f64, share: f64) -> f64 {
    if h <= 0.0 {
        return 0.0;
    }
    h + STAND * (share + (1.0 - share) * h.sqrt())
}

fn hp_frac(m: &Mon) -> f64 {
    if m.fainted || m.hp == 0 {
        0.0
    } else {
        m.hp as f64 / m.maxhp.max(1) as f64
    }
}

fn side_value(st: &State, side: usize, share: f64) -> f64 {
    st.team(side).iter().map(|m| mon_value(hp_frac(m), share)).sum()
}

/// The position for side `us`: its side's value less the other's, and +-`WIN` for a finished game.
pub fn position(st: &State, us: usize, share: f64) -> f64 {
    let v = side_value(st, us, share) - side_value(st, 1 - us, share);
    if !st.ended {
        return v;
    }
    v + match st.winner {
        Winner::Side(s) if s as usize == us => WIN,
        Winner::Side(_) => -WIN,
        _ => 0.0,
    }
}

/// A turn's reward as a line counts it: a gain at turn `t` (1 for the first) times discount^(t-1),
/// a loss in full.
pub fn counted(r: f64, t: u32, discount: f64) -> f64 {
    if r > 0.0 {
        r * discount.powi(t.saturating_sub(1) as i32)
    } else {
        r
    }
}

fn has_cond(st: &State, side: usize, c: Cond) -> bool {
    st.sides[side].conds().iter().any(|x| x.id == c)
}

/// The field as the estimate reads it, with `us` as its own side.
fn field_view(st: &State, us: usize) -> FieldView {
    let mut f = FieldView::default();
    let suppressed = (0..2).any(|s| {
        let sd = &st.sides[s];
        sd.single_occupied() && !sd.single_mon().fainted && sd.single_mon().ability.data().suppress_weather
    });
    if !st.field.weather.id.is_none() && !suppressed {
        f.weather = Some(st.field.weather.id);
    }
    if !st.field.terrain.id.is_none() {
        f.terrain = Some(st.field.terrain.id);
    }
    for c in &st.field.pseudo[..st.field.npseudo as usize] {
        f.trick_room |= c.id == conds::TRICKROOM;
        f.wonder_room |= c.id == conds::WONDERROOM;
        f.gravity |= c.id == conds::GRAVITY;
    }
    for (s, side) in [(0, us), (1, 1 - us)] {
        for (i, c) in [conds::REFLECT, conds::LIGHTSCREEN, conds::AURORAVEIL, conds::TAILWIND, conds::SAFEGUARD].into_iter().enumerate() {
            f.screens[s][i] = has_cond(st, side, c);
        }
    }
    f
}

/// An active Pokemon of the State as the estimate reads it.
fn fighter(m: &Mon, side: Side) -> Fighter {
    Fighter {
        side,
        who: None,
        form: m.species,
        types: [m.types[0], if m.ntypes > 1 { m.types[1] } else { Type::Typeless }],
        stats: [m.maxhp, m.stats[0], m.stats[1], m.stats[2], m.stats[3], m.stats[4]],
        boosts: m.boosts,
        ability: (m.ability.0 != 0).then_some(m.ability),
        item: (!m.item.is_none()).then_some(m.item),
        no_item: m.item.is_none(),
        status: m.status,
        hp: (100.0 * hp_frac(m)) as f32,
        vols: 0,
        active: true,
    }
}

/// The value our active would lose to the opposing active's strongest attack next turn: per usable
/// move, its accuracy times the value lost to one hit at the fixed roll (HP, and the standing value
/// at a faint); the most of these. 0 when the game is over, either active is missing or fainted, or
/// ours is behind a Substitute.
pub fn one_hit(st: &State, us: usize, share: f64) -> f64 {
    let (a, b) = (&st.sides[us], &st.sides[1 - us]);
    if st.ended || !a.single_occupied() || !b.single_occupied() {
        return 0.0;
    }
    let (me, foe) = (a.single_mon(), b.single_mon());
    let h = hp_frac(me);
    if h <= 0.0 || hp_frac(foe) <= 0.0 || a.single_pos().vol(conds::SUBSTITUTE).is_some() {
        return 0.0;
    }
    let field = field_view(st, us);
    let (fm, ff) = (fighter(me, Side::Own), fighter(foe, Side::Opp));
    let lock = b.single_pos().vol(conds::CHOICELOCK).map(|v| v.mv).filter(|m| !m.is_none());
    let v0 = mon_value(h, share);
    let mut worst = 0.0f64;
    for ms in &foe.moves[..foe.nmoves as usize] {
        if ms.id.is_none() || ms.disabled || ms.pp == 0 || lock.map_or(false, |l| l != ms.id) {
            continue;
        }
        let hit = estimate(&field, &ff, ms.id, &fm, None);
        if hit.is_zero() {
            continue;
        }
        let left = h - (hit.frac() * hit.hits) as f64;
        let loss = v0 - if left <= 0.0 { 0.0 } else { mon_value(left, share) };
        worst = worst.max(hit.accuracy as f64 * loss);
    }
    worst
}

/// For each species, learnable damaging moves standing in for unrevealed attacks: one per type and
/// one of another type (coverage), each the strongest plain one (power 100 or less, 90% accuracy or
/// more, no recoil, charge, recharge, self-KO, fixed damage, multiple hits or priority) in the
/// category of its higher attacking base stat, else in the other.
fn placeholder_table() -> &'static Vec<[MoveId; 3]> {
    static T: OnceLock<Vec<[MoveId; 3]>> = OnceLock::new();
    T.get_or_init(|| {
        (0..SPECIES.len())
            .map(|s| {
                let sp = SpeciesId(s as u16);
                let d = sp.data();
                let phys = d.base_stats[1] >= d.base_stats[3];
                let mut out = [MoveId::NONE; 3];
                // slots 0 and 1: each type; slot 2: the strongest of any other type (coverage)
                for k in 0..3 {
                    let ty = if k < 2 { d.types[k] } else { Type::Typeless };
                    if k < 2 && (!ty.is_real() || (k == 1 && ty == d.types[0])) {
                        continue;
                    }
                    let mut best: Option<(bool, u16, MoveId)> = None;
                    for i in 1..MOVES.len() {
                        let mv = MoveId(i as u16);
                        let m = mv.data();
                        let type_ok = if k < 2 { m.ty == ty } else { !d.types.contains(&m.ty) };
                        if !type_ok || m.category == Category::Status || m.base_power == 0 || m.base_power > 100 {
                            continue;
                        }
                        let acc_ok = m.accuracy == ACC_ALWAYS || m.accuracy >= 90;
                        let plain = m.recoil.0 == 0
                            && m.flags & (flag::CHARGE | flag::RECHARGE) == 0
                            && m.selfdestruct == SelfDestruct::No
                            && m.damage == FixedDamage::None
                            && m.ohko == Ohko::No
                            && m.multihit == (0, 0)
                            && m.priority == 0;
                        if !acc_ok || !plain || !obs::can_learn(sp, mv) {
                            continue;
                        }
                        let pref = (m.category == Category::Physical) == phys;
                        let key = (pref, m.base_power, mv);
                        if best.map_or(true, |b| (key.0, key.1) > (b.0, b.1)) {
                            best = Some(key);
                        }
                    }
                    if let Some((_, _, mv)) = best {
                        out[k] = mv;
                    }
                }
                out
            })
            .collect()
    })
}

/// The fixed fill for an opposing Pokemon's moves: its revealed moves, then a placeholder for each
/// of its types no revealed damaging move has, then (`coverage`) the coverage one unless a revealed
/// damaging move is of another type; at most four.
pub fn placeholder_moves(sp: SpeciesId, revealed: &[MoveId], coverage: bool) -> Vec<MoveId> {
    let mut v: Vec<MoveId> = revealed.to_vec();
    let t = placeholder_table();
    let types = sp.data().types;
    let attacks = |pred: &dyn Fn(Type) -> bool| revealed.iter().any(|r| r.data().category != Category::Status && pred(r.data().ty));
    for (k, &mv) in t.get(sp.0 as usize).map_or(&[MoveId::NONE; 3][..], |x| &x[..]).iter().enumerate() {
        if mv.is_none() || v.len() >= 4 || v.contains(&mv) || (k == 2 && !coverage) {
            continue;
        }
        let ty = mv.data().ty;
        let has = if k < 2 { attacks(&|t| t == ty) } else { attacks(&|t| !types.contains(&t)) };
        if !has {
            v.push(mv);
        }
    }
    v
}

/// The opponent's three for `state_from_battle`: the lead, the others it has shown, then the lowest
/// unseen preview indices; and which of the three it has shown.
pub fn opponent_three(b: &Battle, fill: u8) -> (Vec<OppGuess>, [bool; TEAM]) {
    let opp = &b.sides[1];
    let mut slots: Vec<u8> = Vec::with_capacity(TEAM);
    if let Some(l) = (0..6u8).find(|&i| opp.team[i as usize].was_lead) {
        slots.push(l);
    }
    for i in 0..6u8 {
        if opp.team[i as usize].seen && !slots.contains(&i) {
            slots.push(i);
        }
    }
    let mut shown = [false; TEAM];
    for k in 0..slots.len().min(TEAM) {
        shown[k] = true;
    }
    for i in 0..6u8 {
        if slots.len() >= TEAM {
            break;
        }
        let m = &opp.team[i as usize];
        if !slots.contains(&i) && (m.preview.is_some() || m.species.is_some()) {
            slots.push(i);
        }
    }
    let guesses = slots.iter().take(TEAM).map(|&i| base_guess(b, i, fill)).collect();
    (guesses, shown)
}

/// The fixed guess for opposing preview index `i`: its revealed moves filled by `fill`
/// (`placeholder_moves`), the nature and points the caller gives (`players::view::opp_build`),
/// nothing else.
pub fn base_guess(b: &Battle, i: u8, fill: u8) -> OppGuess {
    let m = &b.sides[1].team[i as usize];
    let revealed: Vec<MoveId> = m.moves.iter().flatten().copied().filter(|x| *x != moves::STRUGGLE).collect();
    let moves = match (fill, m.species.or(m.preview)) {
        (1..=2, Some(sp)) => placeholder_moves(sp, &revealed, fill == 2),
        _ => revealed,
    };
    let (nature, points) = match players::view::opp_build(i as usize) {
        Some((n, p)) => (Some(n), Some(p)),
        None => (None, None),
    };
    OppGuess { slot: i, moves, nature, points, ..OppGuess::default() }
}

/// Whether build `c` agrees with all an opposing Pokemon revealed (`worlds::excluded` finds
/// nothing, no evidence fact used): every move it used, the item shown or lost (unless items may
/// have changed hands, `free`), its Mega Stone when it Mega Evolved, and the ability shown (not a
/// Mega form's own).
pub fn agrees(m: &MonState, c: &MonSpec, free: bool) -> bool {
    crate::worlds::excluded(m, 0, c, free).is_none()
}

/// The worlds of `b` (`worlds::worlds`, see the header) with `fill`'s fixed guesses and the default
/// evidence checks: a Pokemon whose build the caller gives (`players::view::opp_build`: the oracle,
/// `sets=pool`) keeps its fixed guess. `key`: the Battle's key mixed with the player's seed.
pub fn opponent_worlds(b: &Battle, fill: u8, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64) -> Vec<World> {
    opponent_worlds_with(b, fill, table, n, rates, key, crate::worlds::Checks::default())
}

/// `opponent_worlds` with the evidence checks `checks`.
pub fn opponent_worlds_with(b: &Battle, fill: u8, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64, checks: crate::worlds::Checks) -> Vec<World> {
    crate::worlds::worlds(b, table, n, rates, key, fill, &|i| players::view::opp_build(i as usize).is_some(), checks)
}

/// `opponent_worlds_with` with a factor on each candidate's count in the draws
/// (`worlds::worlds_scaled`; the accuracy audit's trained predictor).
#[allow(clippy::too_many_arguments)]
pub fn opponent_worlds_scaled(b: &Battle, fill: u8, table: &BuildTable, n: usize, rates: Option<&Rates>, key: u64, checks: crate::worlds::Checks, scale: Option<crate::worlds::Scale>) -> Vec<World> {
    crate::worlds::worlds_scaled(b, table, n, rates, key, fill, &|i| players::view::opp_build(i as usize).is_some(), checks, scale)
}

/// `opponent_three` as one world (`worlds` 1): a build the caller gives
/// (`players::view::opp_build`: the oracle, `sets=pool`) kept as the fixed guess has it (completed
/// when short of something), every other one made by the fill from what it revealed
/// (`complete::fill_build`, from `table`'s prior), in ascending preview index for Item Clause, with
/// the evidence facts of `checks`.
pub fn single_world(b: &Battle, fill: u8, table: &BuildTable, checks: crate::worlds::Checks) -> World {
    let (guesses, shown) = opponent_three(b, fill);
    fill_world(b, fill, table, checks, guesses, shown)
}

/// `single_world`'s rule for the opponent's three `guesses` (their fixed guesses, in the State's
/// team order) with `shown` those that have entered.
fn fill_world(b: &Battle, fill: u8, table: &BuildTable, checks: crate::worlds::Checks, guesses: Vec<OppGuess>, shown: [bool; TEAM]) -> World {
    let opp = &b.sides[1];
    let free = crate::from_battle::items_may_move(b);
    let mut three: Vec<u8> = guesses.iter().map(|g| g.slot).collect();
    three.sort();
    let mut members: Vec<Member> = guesses.into_iter().enumerate().map(|(k, g)| Member { slot: g.slot, shown: shown.get(k).copied().unwrap_or(false), guess: g, given: true, passed_over: 0, reasons: [0; crate::worlds::N_EXCLUSIONS], dropped: 0, repaired: None, speed_dropped: 0, build: crate::complete::BuildKind::Given, movefix: Vec::new(), topped: false, replaced: None, kinds: 0, damage: Default::default() }).collect();
    let mut drawn: Vec<ItemId> = Vec::new();
    for &slot in &three {
        let Some(mem) = members.iter_mut().find(|x| x.slot == slot) else { continue };
        let m = &opp.team[slot as usize];
        let speed: Vec<battle::speed::SpeedFact> = crate::worlds::speed_facts(b, slot as usize, checks, free);
        let hard = crate::worlds::hard_items(b, slot, checks, free);
        let cx = crate::complete::Ctx { prior: table.prior(), fill, facts: b.facts.mons[slot as usize] & checks.mask(), speed: &speed, speedfix: checks.speedfix, speedhp: checks.speedhp, free, hard: &hard };
        let mut taken = crate::worlds::known_items(b, slot);
        taken.extend(drawn.iter().copied());
        if players::view::opp_build(slot as usize).is_none() {
            let f = crate::complete::fill_build(m, &OppGuess { slot, ..OppGuess::default() }, &taken, &cx);
            mem.guess = f.guess;
            mem.repaired = f.repaired;
            mem.speed_dropped = f.speed_dropped;
            mem.build = crate::complete::BuildKind::Generated;
        } else if !crate::complete::problems(m, &mem.guess, free).is_empty() {
            mem.guess = crate::complete::fill_build(m, &mem.guess, &taken, &cx).guess;
            mem.topped = true;
        }
        debug_assert!(crate::complete::problems(m, &mem.guess, free).is_empty(), "an incomplete build in the world: {:?}", mem.guess);
        if let Some(it) = mem.guess.item.filter(|i| !i.is_none()) {
            drawn.push(it);
        }
    }
    let holders = crate::worlds::stone_holders(b, &members);
    World { completion: 0, three: three.iter().map(|d| char::from(b'0' + d)).collect(), draw: 0, weight: 1.0, members, holders, theirmega: None }
}

/// What keeps the builds of world `w` of Battle `b` from being complete (`complete::problems`), per
/// member.
pub fn world_problems(b: &Battle, w: &World) -> Vec<String> {
    let free = crate::from_battle::items_may_move(b);
    w.members.iter().flat_map(|m| crate::complete::problems(&b.sides[1].team[m.slot as usize], &m.guess, free)).collect()
}

/// Rule counts; then, per decision searched and opposing Pokemon in its worlds, how its build was
/// made (the furthest from the table over its worlds: given, exact, matched by function, generated
/// by the fill), how many of those were topped up, and world members whose build is incomplete
/// (`complete::problems`; zero unless a bug; team preview's worlds with a scorer counted too); team
/// previews with a scorer that fell back to the matchup preview, or with `previewplayouts` to
/// section 2.2's pick after a failed playout call (`preview_fallback`, not in `fallback`). Then
/// `theirmega`: decisions searched in worlds and team previews with a scorer where the option
/// weighted or left out a world. Last, for the team preview rules on their worlds, `theirlead` and
/// `previewmega`: team previews with a scorer where the rule removed (world, lead) entries.
pub const RULES: &[&str] = &["decisions", "single", "search", "search_replace", "depth2", "fallback", "preview", "worlds", "facts_dropped", "builds_given", "builds_exact", "builds_matched", "builds_generated", "builds_topped", "builds_incomplete", "preview_fallback", "excl_sitrus_berry", "excl_focus_sash", "excl_item_clause", "items_replaced", "damage", "speed_item", "theirmega", "theirlead", "previewmega"];
const R_DECISIONS: usize = 0;
const R_SINGLE: usize = 1;
const R_SEARCH: usize = 2;
const R_REPLACE: usize = 3;
const R_DEEP: usize = 4;
const R_FALLBACK: usize = 5;
const R_PREVIEW: usize = 6;
const R_WORLDS: usize = 7;
const R_DROPPED: usize = 8;
const R_BUILDS: usize = 9;
const R_TOPPED: usize = 13;
const R_INCOMPLETE: usize = 14;
const R_PREVIEW_FALLBACK: usize = 15;
/// per decision with worlds and opposing Pokemon in them: the Sitrus Berry and Focus Sash checks
/// and Item Clause (against items another of theirs had) excluded or replaced at least one
/// candidate (`Member::kinds`), and a world gave it a replaced item (`Member::replaced`)
const R_EXCL: usize = 16;
const R_REPLACED: usize = 19;
/// per decision and opposing Pokemon: its damage facts down-weighted or excluded a candidate
const R_DAMAGE: usize = 20;
/// per decision and opposing Pokemon: a build drawn holds the Choice Scarf the speed repair gave it
const R_SPEED_ITEM: usize = 21;
/// per decision searched in worlds, and per team preview with a scorer, where `theirmega` weighted
/// (or left out) a world (`worlds::one_mega`)
const R_THEIRMEGA: usize = 22;
/// per team preview with a scorer where `theirlead` removed (world, lead) entries of their worlds
const R_THEIRLEAD: usize = 23;
/// per team preview with a scorer where `previewmega` removed (world, lead) entries of their worlds
const R_PREVIEWMEGA: usize = 24;

/// The last decision's search, for `search_notes`.
struct Last {
    an: Analysis,
    b: Battle,
    kind: ReqKind,
    ms: f64,
    chosen: usize,
}

/// The `lookahead` Player. Keeps nothing between decisions but its rule counts, its tables and the
/// last decision's search for its notes (one may serve many games).
pub struct LookaheadPlayer {
    /// the options
    pub cfg: Config,
    fallback: MaxDamagePlayer,
    est: Estimator,
    /// the builds file's table, else the pool's (set by `use_pool`), else the shipped pool's
    table: Option<Arc<BuildTable>>,
    /// with `teammates`, `decay` or `opggweight`: the pool in use (`use_pool_sets`; None: the
    /// shipped pool), and the last battle's weighed table with its weighting (`table_for`)
    weigh_pool: Option<Arc<(Vec<[MonSpec; 6]>, Vec<Option<String>>, Vec<players::TeamSets>)>>,
    weighed: Option<(crate::sets::Weigh, Arc<BuildTable>)>,
    /// the brings file's rates
    rates: Option<Arc<Rates>>,
    /// the leads file's counts
    leads: Option<Arc<crate::worlds::Leads>>,
    last: Option<Box<Last>>,
    /// the rule counts (`RULES`)
    pub fired: Fired,
    /// decisions each rule mask closed something at (`masks::FIRED`)
    pub mask_fired: Fired,
    /// the caller's scorer (contracts/SCORER.md), in place of the built-in reward
    scorer: Option<Box<dyn Scorer>>,
    /// with a scorer: its counts and times (`SCORER_COUNTS`)
    pub scorer_counts: Fired,
    /// who answered the last decision ("scorer", "single", "fallback", "none") and why the fallback
    /// did
    answered: Option<(&'static str, Option<String>)>,
    /// with a scorer that wants a history: our requests per battle key, with a last-use tick
    /// (`record`)
    requests: std::collections::HashMap<(u64, u64), (u64, Vec<(ReqKind, Battle)>)>,
    tick: u64,
    /// with a scorer: the last team preview's notes (`notes.search` of its reply), until the next
    /// decision
    preview_notes: Option<Json>,
    /// with a scorer: its calls and levels as measured, kept across decisions (the time budget's
    /// prediction)
    pub timing: ScorerTiming,
    /// with a scorer and `threads` above 1: the threads building the turn search's positions (made
    /// at the first search)
    pool: Option<Arc<crate::pool::Pool>>,
}

/// With a scorer: decisions searched, calls, positions asked, leaves at a finished game,
/// microseconds building the positions' arrays and in the scorer, failed calls; then (depth 2 and
/// up) the turns reached summed over decisions, positions of ours searched one turn further,
/// opposing replies the worst-reply guard added, positions where our odds were missing (the
/// built-in fallback ranked our actions), and decisions the time budget cut short. Team previews
/// scored apart (not in the counts above): previews asked of the scorer (one call each), their
/// positions, microseconds building them and in the scorer, failed preview calls, previews the
/// preview budget (`previewms`) cut short. Team previews by playouts (`previewplayouts`,
/// contracts/SCORER.md section 2.3; not in the counts above): previews that played out, playouts
/// started, their calls and positions, microseconds building them (the steps, choices and arrays)
/// and in the scorer, playouts cut at `previewturns`, playouts cut by the time limit (valued at
/// their last position), previews the time limit stopped, positions where our odds were missing
/// (the built-in one-turn worst case chose our action), replace requests of a playout where the
/// engine's first replacement stood in for ours (`replace_fixed`). Then (`cache`) positions of the
/// turn search the transposition cache found again (not asked again). Then (`memory_mb`) decisions
/// the memory bound cut (a level pruned or dropped, worlds left out of the first call).
pub const SCORER_COUNTS: &[&str] = &["scorer_decisions", "scorer_calls", "scorer_positions", "scorer_ended", "scorer_obs_us", "scorer_us", "scorer_errors", "scorer_history", "scorer_replaced", "scorer_capped", "scorer_levels", "scorer_expanded", "scorer_guard", "scorer_ours_missing", "scorer_budget", "scorer_previews", "scorer_preview_positions", "scorer_preview_obs_us", "scorer_preview_us", "scorer_preview_errors", "scorer_preview_budget", "scorer_playout_previews", "scorer_playouts", "scorer_playout_calls", "scorer_playout_positions", "scorer_playout_obs_us", "scorer_playout_us", "scorer_playout_capped", "scorer_playout_cut", "scorer_playout_budget", "scorer_playout_ours_missing", "scorer_playout_replace_fixed", "scorer_cache_hits", "scorer_memory"];
const S_DECISIONS: usize = 0;
const S_CALLS: usize = 1;
const S_POSITIONS: usize = 2;
const S_ENDED: usize = 3;
const S_OBS_US: usize = 4;
const S_US: usize = 5;
const S_ERRORS: usize = 6;
const S_HISTORY: usize = 7;
const S_REPLACED: usize = 8;
const S_CAPPED: usize = 9;
const S_LEVELS: usize = 10;
const S_EXPANDED: usize = 11;
const S_GUARD: usize = 12;
const S_OURS_MISSING: usize = 13;
const S_BUDGET: usize = 14;
const S_PREVIEWS: usize = 15;
const S_PREVIEW_POSITIONS: usize = 16;
const S_PREVIEW_OBS_US: usize = 17;
const S_PREVIEW_US: usize = 18;
const S_PREVIEW_ERRORS: usize = 19;
const S_PREVIEW_BUDGET: usize = 20;
const S_PLAYOUT_PREVIEWS: usize = 21;
const S_PLAYOUTS: usize = 22;
const S_PLAYOUT_CALLS: usize = 23;
const S_PLAYOUT_POSITIONS: usize = 24;
const S_PLAYOUT_OBS_US: usize = 25;
const S_PLAYOUT_US: usize = 26;
const S_PLAYOUT_CAPPED: usize = 27;
const S_PLAYOUT_CUT: usize = 28;
const S_PLAYOUT_BUDGET: usize = 29;
const S_PLAYOUT_OURS_MISSING: usize = 30;
const S_PLAYOUT_REPLACE_FIXED: usize = 31;
const S_CACHE_HITS: usize = 32;
const S_MEMORY: usize = 33;

impl LookaheadPlayer {
    /// The player with these options and the built-in reward; the builds, brings and leads files
    /// are read here (a file that cannot be read is left out).
    pub fn new(cfg: Config) -> LookaheadPlayer {
        let table = cfg.builds.as_deref().and_then(|p| crate::sets::builds_file_filtered(p, &cfg.filter).ok());
        let rates = cfg.brings.as_deref().and_then(|p| crate::worlds::rates_file(p).ok());
        let leads = cfg.leads.as_deref().and_then(|p| crate::worlds::leads_file(p).ok());
        LookaheadPlayer { cfg, fallback: MaxDamagePlayer::default(), est: Estimator::default(), table, rates, leads, weigh_pool: None, weighed: None, last: None, fired: Fired::new(RULES), mask_fired: Fired::new(crate::masks::FIRED), scorer: None, scorer_counts: Fired::new(SCORER_COUNTS), requests: Default::default(), tick: 0, answered: None, preview_notes: None, timing: ScorerTiming::default(), pool: None }
    }

    /// The player with a caller's scorer in place of the built-in reward (contracts/SCORER.md):
    /// depth 1 unless stated (1..=`MAX_SCORER_DEPTH`; deeper is refused), one draw per pair unless
    /// `samples` is stated.
    pub fn with_scorer(cfg: Config, scorer: Box<dyn Scorer>) -> Result<LookaheadPlayer, String> {
        let mut p = LookaheadPlayer::new(cfg);
        p.set_scorer(scorer)?;
        Ok(p)
    }

    /// Puts a scorer in place of the built-in reward (see `with_scorer`).
    pub fn set_scorer(&mut self, scorer: Box<dyn Scorer>) -> Result<(), String> {
        let given = |k: &str| self.cfg.given.iter().any(|x| x == k);
        if given("depth") && self.cfg.depth > MAX_SCORER_DEPTH {
            return Err(format!("lookahead with a scorer searches at most {} turns: depth={} is refused (depth 1..{})", MAX_SCORER_DEPTH, self.cfg.depth, MAX_SCORER_DEPTH));
        }
        let (lo, hi) = scorer.scale();
        if !(lo.is_finite() && hi.is_finite() && lo < hi) {
            return Err(format!("scorer: its scale ({}, {}) needs a bottom below the top", lo, hi));
        }
        if !given("depth") {
            self.cfg.depth = 1;
        }
        if !given("samples") {
            self.cfg.samples = 1;
        }
        self.scorer = Some(scorer);
        self.timing = ScorerTiming::default();
        Ok(())
    }

    /// Whether a caller's scorer is set.
    pub fn has_scorer(&self) -> bool {
        self.scorer.is_some()
    }

    /// The threads the turn search with a scorer builds its positions on (`threads`; 0:
    /// `default_threads`).
    pub fn search_threads(&self) -> usize {
        if self.cfg.threads > 0 { self.cfg.threads as usize } else { default_threads() }
    }

    /// The pool of `search_threads` threads, None for one thread (made once, again when `threads`
    /// changed).
    fn search_pool(&mut self) -> Option<Arc<crate::pool::Pool>> {
        let t = self.search_threads();
        if t <= 1 {
            self.pool = None;
            return None;
        }
        if self.pool.as_ref().map_or(true, |p| p.threads() != t) {
            self.pool = Some(Arc::new(crate::pool::Pool::new(t)));
        }
        self.pool.clone()
    }

    /// After a decision's answer `a`: each rule that closed something counted once, and an answer
    /// the rule masks close (the fallback's) replaced by the fallback's best open action.
    fn rule_guard(&mut self, b: &Battle, kind: ReqKind, l: &battle::Legal, a: usize) -> usize {
        if self.cfg.rules.is_off() {
            return a;
        }
        let closed = match self.last.as_ref() {
            Some(last) => last.an.closed.clone(),
            None => crate::masks::closed(&self.cfg.rules, b, kind),
        };
        let mut seen = [false; crate::masks::NAMES.len()];
        for (_, r) in &closed {
            if !std::mem::replace(&mut seen[*r as usize], true) {
                self.mask_fired.hit(*r as usize);
            }
        }
        if !closed.iter().any(|x| x.0 == a) {
            return a;
        }
        let mut open = *l;
        for (x, _) in &closed {
            open.mask[*x] = false;
        }
        self.est.reset(b);
        players::max_damage::choose(b, &open, &self.fallback.opts, &mut self.est)
    }
    /// The player of a built-in name (`lookahead@...`); None when the name or its options are
    /// refused.
    pub fn by_name(name: &str) -> Option<LookaheadPlayer> {
        Config::parse(name).map(LookaheadPlayer::new)
    }
    /// The builds file's table, else the pool's, else the shipped pool's (each over the teams or
    /// sightings the date filter keeps): drawn from with worlds, the fill's prior with one world
    /// too.
    fn table(&mut self) -> Arc<BuildTable> {
        let (f, w) = (self.cfg.filter.clone(), self.cfg.seenweight);
        self.table.get_or_insert_with(|| crate::sets::default_builds_seen(&f, w)).clone()
    }
    /// Whether the table is weighed per battle (`teammates`, `decay` or `opggweight` given, no
    /// `builds`).
    fn weighs(&self) -> bool {
        self.cfg.builds.is_none() && (self.cfg.teammates > 0.0 || self.cfg.decay > 0.0 || self.cfg.seencap > 0 || self.cfg.opggweight.is_some() || self.cfg.backoff.is_some() || self.cfg.ladderweight.is_some() || self.cfg.plainweight.is_some() || self.cfg.guessweight.is_some())
    }
    /// `table`, or with `teammates`, `decay` or `opggweight` the pool's (else the shipped pool's)
    /// weighed for Battle `b` (`sets::BuildTable::of_pool_weighed`: its preview six, today's date),
    /// kept while the weighting stays the same.
    fn table_for(&mut self, b: &Battle) -> Arc<BuildTable> {
        if !self.weighs() {
            return self.table();
        }
        let w = crate::sets::Weigh {
            before: None,
            day: (self.cfg.decay > 0.0).then(today),
            decay: self.cfg.decay,
            seencap: self.cfg.seencap,
            teammates: self.cfg.teammates,
            preview: if self.cfg.teammates > 0.0 { b.sides[1].team.iter().filter_map(|m| m.preview.or(m.species)).collect() } else { Vec::new() },
            opgg: self.cfg.opggweight,
            ladder: self.cfg.ladderweight,
            plain: self.cfg.plainweight,
            guess: self.cfg.guessweight,
            backoff: self.cfg.backoff.map(|l| crate::sets::Backoff { lambda: l, k: self.cfg.backoffk, ..crate::sets::Backoff::default() }),
        };
        if let Some((k, t)) = &self.weighed {
            if *k == w {
                return t.clone();
            }
        }
        // with `teammates` the table depends on the battle's preview: made per battle; else shared
        // across players (`sets::weighed_cached`)
        let t = if self.cfg.teammates > 0.0 {
            Arc::new(match &self.weigh_pool {
                Some(p) => BuildTable::of_pool_weighed(&p.0, &p.1, &p.2, &self.cfg.filter, self.cfg.seenweight, &w),
                None => crate::sets::shipped_weighed(&self.cfg.filter, self.cfg.seenweight, &w),
            })
        } else {
            crate::sets::weighed_cached(self.weigh_pool.as_ref(), &self.cfg.filter, self.cfg.seenweight, &w)
        };
        self.weighed = Some((w, t.clone()));
        t
    }
}

/// Today's date (UTC) as days from 1970-01-01 (`decay`).
fn today() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

/// One side's choices at a State: `None` alone when it does not choose.
fn side_choices(st: &State, side: usize, shown: Option<&[bool; TEAM]>) -> Vec<Option<Choice>> {
    let o = st.options()[side];
    if !matches!(o.kind, Kind::Turn | Kind::Replace) {
        return vec![None];
    }
    let mut v = Vec::with_capacity(11);
    each_turn_action(&o, |a| {
        let ok = match (a, shown) {
            (8..=10, Some(s)) => s[(a - 8) as usize],
            _ => true,
        };
        if ok {
            if let Some(c) = choice_of(&o, a) {
                v.push(Some(c));
            }
        }
    });
    if v.is_empty() {
        // only unshown Pokemon to send in: they stand in
        each_turn_action(&o, |a| v.extend(choice_of(&o, a).map(Some)));
    }
    if v.is_empty() {
        v.push(None);
    }
    v
}

/// Mean of the `k` smallest of `row` (NaN entries, failed steps, are left out). None when all
/// failed.
fn worst_mean(row: &[f64], k: usize) -> Option<f64> {
    let mut v: Vec<f64> = row.iter().copied().filter(|x| !x.is_nan()).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let k = k.clamp(1, v.len());
    Some(v[..k].iter().sum::<f64>() / k as f64)
}

/// The index of the best score; ties to the first (the lower action).
fn best_of(scores: &[Option<f64>]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (i, s) in scores.iter().enumerate() {
        if let Some(x) = *s {
            if best.map_or(true, |(_, b)| x > b) {
                best = Some((i, x));
            }
        }
    }
    best.map(|b| b.0)
}

struct Search<'a> {
    cfg: &'a Config,
    us: usize,
    /// the opponent may switch only to these (one world); None: to any of its three
    shown: Option<[bool; TEAM]>,
    /// engine steps taken
    steps: Cell<u64>,
}

impl Search<'_> {
    fn step(&self, st: &State, ours: Option<Choice>, theirs: Option<Choice>, seed: u64) -> Option<State> {
        self.steps.set(self.steps.get() + 1);
        let mut s = *st;
        let mut ch = [None, None];
        ch[self.us] = ours;
        ch[1 - self.us] = theirs;
        let mut r = Seeded::new(seed);
        s.step(ch, &mut r).ok().map(|_| s)
    }

    fn position(&self, st: &State) -> f64 {
        position(st, self.us, self.cfg.share)
    }

    /// The end of a line: the one hit taken, unless the game is over.
    fn leaf(&self, st: &State) -> f64 {
        if self.cfg.onehit {
            -one_hit(st, self.us, self.cfg.share)
        } else {
            0.0
        }
    }

    /// matrix[our i][their j]: the mean over `n` draws of the turn's counted reward (turn `t`) plus
    /// `cont` of the position reached (NaN when the step failed).
    #[allow(clippy::too_many_arguments)]
    fn matrix(&self, st: &State, ours: &[Option<Choice>], theirs: &[Option<Choice>], n: usize, seed: u64, t: u32, cont: &mut dyn FnMut(&State, u64) -> f64) -> Vec<Vec<f64>> {
        let p0 = self.position(st);
        let mut m = vec![vec![0.0; theirs.len()]; ours.len()];
        for (i, &a) in ours.iter().enumerate() {
            for (j, &o) in theirs.iter().enumerate() {
                let mut sum = 0.0;
                for k in 0..n {
                    let s0 = mix(seed, (j * 64 + k) as u64);
                    match self.step(st, a, o, s0) {
                        Some(s) => sum += counted(self.position(&s) - p0, t, self.cfg.discount) + cont(&s, s0),
                        None => {
                            sum = f64::NAN;
                            break;
                        }
                    }
                }
                m[i][j] = sum / n as f64;
            }
        }
        m
    }

    /// Re-scores our actions `order`, each against its `width` worst replies in `m`, one turn
    /// deeper: the turn's reward plus a search of `d` - 1 turns from each of `n` drawn positions
    /// (the draws of `m`).
    #[allow(clippy::too_many_arguments)]
    fn deeper(&self, st: &State, ours: &[Option<Choice>], theirs: &[Option<Choice>], m: &[Vec<f64>], order: &[usize], n: usize, seed: u64, t: u32, d: u8) -> Vec<Option<f64>> {
        let p0 = self.position(st);
        let width = self.cfg.width as usize;
        let mut deep: Vec<Option<f64>> = vec![None; ours.len()];
        for &i in order {
            let mut js: Vec<usize> = (0..theirs.len()).filter(|&j| !m[i][j].is_nan()).collect();
            js.sort_by(|&x, &y| m[i][x].partial_cmp(&m[i][y]).unwrap().then(x.cmp(&y)));
            js.truncate(width);
            let mut row = Vec::with_capacity(js.len());
            for &j in &js {
                let mut sum = 0.0;
                let mut ok = true;
                for k in 0..n {
                    let s0 = mix(seed, (j * 64 + k) as u64);
                    match self.step(st, ours[i], theirs[j], s0) {
                        Some(s) => sum += counted(self.position(&s) - p0, t, self.cfg.discount) + self.value(&s, t + 1, d - 1, mix(s0, 11)),
                        None => ok = false,
                    }
                }
                row.push(if ok { sum / n as f64 } else { f64::NAN });
            }
            deep[i] = worst_mean(&row, self.cfg.replies as usize);
        }
        deep
    }

    /// The value of the next `d` turns from `st` (turn `t` first), one draw per pair: the best
    /// action's score as at the root; the leaf where the game is over or we do not choose a turn.
    fn value(&self, st: &State, t: u32, d: u8, seed: u64) -> f64 {
        if st.ended || d == 0 || !matches!(st.options()[self.us].kind, Kind::Turn) {
            return self.leaf(st);
        }
        let ours = side_choices(st, self.us, None);
        let theirs = side_choices(st, 1 - self.us, self.shown.as_ref());
        let m = self.matrix(st, &ours, &theirs, 1, seed, t, &mut |s, _| self.leaf(s));
        let first: Vec<Option<f64>> = m.iter().map(|r| worst_mean(r, self.cfg.replies as usize)).collect();
        let best = |v: &[Option<f64>]| v.iter().flatten().copied().fold(None, |b: Option<f64>, x| Some(b.map_or(x, |b| b.max(x))));
        if d >= 2 && ours.len() > 1 {
            let order = top(&first, self.cfg.width as usize);
            if let Some(x) = best(&self.deeper(st, &ours, &theirs, &m, &order, 1, seed, t, d)) {
                return x;
            }
        }
        best(&first).unwrap_or_else(|| self.leaf(st))
    }
}

/// One opposing world member as `notes.search` writes it (contracts/LIVE.md section 3).
fn member_json(opp: &battle::SideState, m: &Member) -> Json {
    let g = &m.guess;
    let mon = &opp.team[m.slot as usize];
    let mut x = Json::obj();
    x.set("mon", mon.species.or(mon.preview).map_or(Json::Null, |s| Json::from(s.id())));
    x.set("shown", m.shown);
    x.set("item", g.item.map_or(Json::Null, |i| Json::from(if i.is_none() { "" } else { i.id() })));
    x.set("ability", g.ability.map_or(Json::Null, |a| Json::from(a.id())));
    x.set("nature", g.nature.and_then(|n| NATURES.get(n as usize)).map_or(Json::Null, |n| Json::from(n.id)));
    x.set("points", g.points.map_or(Json::Null, |p| Json::from(p.iter().map(|&v| Json::from(v as i64)).collect::<Vec<_>>())));
    x.set("moves", g.moves.iter().map(|mv| Json::from(mv.id())).collect::<Vec<_>>());
    x.set("given", m.given);
    x.set("build", m.build.name());
    if !m.movefix.is_empty() {
        x.set("movefix", m.movefix.iter().map(|(o, i)| {
            let mut f = Json::obj();
            f.set("out", o.id());
            f.set("in", i.id());
            f
        }).collect::<Vec<_>>());
    }
    if m.topped {
        x.set("topped", true);
    }
    // a build holding its own Mega Stone: whether it may still evolve (one Mega Evolution per side:
    // after their first, a teammate keeps its stone and its base form)
    let sp = mon.species.or(mon.preview);
    if let (Some(sp), Some(it)) = (sp, g.item) {
        if it.data().mega_stone.iter().any(|(from, _)| *from == sp) && !mon.mega {
            x.set("can_mega", !opp.mega_used);
        }
    }
    if let Some((from, why)) = m.replaced {
        let mut r = Json::obj();
        r.set("item", from.id());
        r.set("why", EXCLUSIONS.iter().find(|e| e.0 == why).map_or("", |e| e.1));
        x.set("replaced", r);
    }
    x.set("passed_over", m.passed_over as i64);
    let mut why = Json::obj();
    for (k, (_, name)) in EXCLUSIONS.iter().enumerate() {
        why.set(name, m.reasons[k] as i64);
    }
    x.set("reasons", why);
    let mut dropped: Vec<Json> = (0..battle::facts::N_FACTS).filter(|k| m.dropped & (1 << k) != 0).map(|k| Json::from(battle::facts::fact_name(k))).collect();
    if m.speed_dropped > 0 {
        dropped.push(Json::from("speed"));
    }
    if m.damage.dropped {
        dropped.push(Json::from("damage"));
    }
    x.set("dropped", dropped);
    if m.damage.facts > 0 {
        let mut d = Json::obj();
        d.set("facts", m.damage.facts as i64);
        d.set("down", m.damage.down as i64);
        d.set("fails", m.damage.fails.map_or(Json::Null, |f| Json::from(f as i64)));
        x.set("damage", d);
    }
    if let Some(r) = &m.repaired {
        let pts = |p: &[u8; 6]| Json::from(p.iter().map(|&v| Json::from(v as i64)).collect::<Vec<_>>());
        let mut f = Json::obj();
        f.set("nature_before", NATURES[r.nature_before as usize % NATURES.len()].id);
        f.set("points_before", pts(&r.points_before));
        f.set("nature", NATURES[r.nature as usize % NATURES.len()].id);
        f.set("points", pts(&r.points));
        f.set("donor", r.donor.map_or(Json::Null, |d| Json::from(["hp", "atk", "def", "spa", "spd", "spe"][d])));
        if r.item_changed() {
            f.set("item_before", if r.item_before.is_none() { "" } else { r.item_before.id() });
            f.set("item", r.item.id());
        }
        x.set("repaired", f);
    }
    x
}

/// Side `side`'s choice at `st` as LIVE writes an order: a move by id with `mega`, a switch by
/// species.
fn their_order(st: &State, side: usize, c: Option<Choice>) -> Json {
    let mut o = Json::obj();
    match c {
        None => return Json::Null,
        Some(Choice::Move { index, mega }) => {
            let sd = &st.sides[side];
            let mv = if index == cg_engine::sim::battle::STRUGGLE || !sd.single_occupied() {
                moves::STRUGGLE
            } else {
                sd.single_mon().moves.get(index as usize).map_or(moves::STRUGGLE, |m| m.id)
            };
            o.set("kind", "move");
            o.set("move", mv.id());
            o.set("mega", mega);
        }
        Some(Choice::Switch(s)) => {
            o.set("kind", "switch");
            o.set("mon", st.sides[side].mons.get(s as usize).map_or(Json::Null, |m| Json::from(m.set_species.id())));
        }
    }
    o
}

/// The indices of the `k` best scores (ties to the lower index).
fn top(scores: &[Option<f64>], k: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).filter(|&i| scores[i].is_some()).collect();
    order.sort_by(|&x, &y| scores[y].partial_cmp(&scores[x]).unwrap().then(x.cmp(&y)));
    order.truncate(k);
    order
}

/// The root actions searched deeper when the root is pruned (contracts/SCORER.md section 2.1 step
/// 5): the best `rootkeep` by their depth-1 scores (ties to the lower index), then, with `margin`
/// above 0, every other whose score is within `margin` of the best one's, the best first, until
/// `max` are kept in all (never fewer than `rootkeep`).
pub fn root_order(scores: &[Option<f64>], rootkeep: usize, margin: f64, max: usize) -> Vec<usize> {
    let mut order = top(scores, rootkeep.max(if margin > 0.0 { max } else { 0 }));
    if order.len() > rootkeep {
        let best = scores[order[0]].unwrap();
        let within = order[rootkeep..].iter().take_while(|&&i| scores[i].unwrap() >= best - margin).count();
        order.truncate(rootkeep + within);
    }
    order
}

/// Per action, the weighted mean of the worlds' scores that exist (the weights of those
/// renormalised).
fn mean_scores(per_world: &[Vec<Option<f64>>], weights: &[f64], n: usize) -> Vec<Option<f64>> {
    (0..n)
        .map(|i| {
            let (mut sum, mut w) = (0.0, 0.0);
            for (s, x) in per_world.iter().zip(weights) {
                if let Some(v) = s[i] {
                    sum += v * x;
                    w += x;
                }
            }
            (w > 0.0).then(|| sum / w)
        })
        .collect()
}

/// One world of a search: its guess and what the search saw in it.
#[derive(Clone, Debug)]
pub struct WorldRun {
    /// `worlds::World::id`
    pub id: String,
    /// the world's weight in the action scores
    pub weight: f64,
    /// the opponent's three in the State's team order, with their guessed builds
    pub members: Vec<Member>,
    /// the opponent's choices in this world
    pub theirs: Vec<Option<Choice>>,
    /// one-turn line scores, our action by their choice (NaN: the step failed)
    pub matrix: Vec<Vec<f64>>,
    /// this world's final score per action
    pub scores: Vec<Option<f64>>,
    /// the State built for this world
    pub state: State,
    /// with a scorer: the reply odds of each of `theirs` (mapped and renormalised), its action in
    /// our observation (0..13, `labels::opp_entries`), and the root's value; else empty and None
    pub odds: Vec<f64>,
    pub opp_actions: Vec<i8>,
    pub value: Option<f64>,
    /// with a scorer searched deeper than one turn: per action, the replies its score was taken
    /// over (None: every one, or the action was not searched deeper); else empty
    pub kept: Vec<Option<Vec<usize>>>,
    /// `worlds::World::holders` and `worlds::World::theirmega`
    pub holders: u8,
    pub theirmega: Option<bool>,
    /// with a scorer and `rewardmix` above 0: per action the parts of `scores`, the scorer's and
    /// the reward's (f(R)) on the scorer's scale, (1 - W) x the first + W x the second (None where
    /// the score is None); else None
    pub parts: Option<Vec<Option<(f64, f64)>>>,
}

fn panic_text(p: &Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<&str>().map(|x| x.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default()
}

/// The history store's key of our Battle: the battle's key and our side (our team as brought to
/// preview), so the two seats of one game are kept apart (unless both brought the very same six).
fn store_key(b: &Battle) -> (u64, u64) {
    let mut h = 0x5eed_u64;
    for s in &b.sets[..(b.n_own as usize).min(6)] {
        h = mix(h, s.species.0 as u64);
        h = mix(h, s.item.map_or(0, |i| i.0 as u64 + 1));
        for m in s.moves.iter() {
            h = mix(h, m.map_or(0, |m| m.0 as u64 + 1));
        }
    }
    (b.key, h)
}

/// A reason as the notes carry it: at most 200 characters, "..." included.
fn short(w: &str) -> String {
    if w.chars().count() <= 200 {
        return w.to_string();
    }
    let mut t: String = w.chars().take(197).collect();
    t.push_str("...");
    t
}

/// Battles whose requests the scorer's history store keeps at once.
pub const MAX_BATTLES: usize = 1024;
/// Replacement steps played on after a step before the pair is left out.
pub const MAX_AFTER: u8 = 4;

/// A pair's line after its step: a fixed value (a finished game; NaN: left out), a position asked
/// (its decision index), or replacements to play: per our replacement, per theirs.
enum Node {
    Fixed(f64),
    Pos(usize),
    Choose(Vec<Vec<Node>>),
}

impl Node {
    /// Over our replacements the best, over theirs blend x mean + (1 - blend) x worst (equal odds).
    /// `values`: per decision index, the scorer's value or the value backed up from a deeper
    /// search.
    fn value(&self, values: &[f64], blend: f64) -> f64 {
        match self {
            Node::Fixed(v) => *v,
            Node::Pos(p) => {
                let v = values[*p];
                if v.is_finite() {
                    v
                } else {
                    f64::NAN
                }
            }
            Node::Choose(rows) => rows
                .iter()
                .filter_map(|r| {
                    let vs: Vec<f64> = r.iter().map(|x| x.value(values, blend)).collect();
                    crate::scorer::blended(&vs, &vec![1.0; vs.len()], blend)
                })
                .fold(f64::NAN, |b, x| if b.is_nan() || x > b { x } else { b }),
        }
    }

    /// The decision indices of the positions asked in this line.
    fn leaves(&self, out: &mut Vec<usize>) {
        match self {
            Node::Fixed(_) => {}
            Node::Pos(p) => out.push(*p),
            Node::Choose(rows) => rows.iter().flatten().for_each(|x| x.leaves(out)),
        }
    }

    /// Its decision indices moved by `by` (a world's build put in its place in the call).
    fn shift(&mut self, by: usize) {
        match self {
            Node::Fixed(_) => {}
            Node::Pos(p) => *p += by,
            Node::Choose(rows) => rows.iter_mut().flatten().for_each(|x| x.shift(by)),
        }
    }
}

/// A leaf kept to be searched one turn further: its State, our view there and the seed of the step
/// that reached it; with `rewardmix` its line's built-in reward from the root without the leaf's
/// one hit (`Mix`; else 0, never read).
struct Kept {
    st: State,
    v: crate::views::Views,
    seed: u64,
    r: f64,
}

/// `rewardmix` W above 0 with a scorer (`contracts/SCORER.md` section 2.1 step 6): each line end's
/// value v becomes (1 - W) x v + W x f(R) once the scorer has answered, R the line's built-in
/// reward from the decision's root as the search without a scorer sums it (each turn's `counted`
/// change of `position`, replacements played on inside a turn part of it, less the leaf's `one_hit`
/// with `onehit`), f(R) = mid + half x tanh(R / `rewardscale`) on the scorer's scale. Turn t is the
/// level, at a replace root the level less one (at least 1): the replacement and the next turn both
/// count as the first.
#[derive(Clone, Copy, Debug)]
struct Mix {
    w: f64,
    scale_r: f64,
    share: f64,
    discount: f64,
    onehit: bool,
    mid: f64,
    half: f64,
    replace: bool,
}

impl Mix {
    /// A line's reward on the scorer's scale.
    fn f(&self, r: f64) -> f64 {
        self.mid + self.half * (r / self.scale_r).tanh()
    }

    /// A line end's value `v` mixed with its reward `r` (NaN: none, `v` kept).
    fn mixed(&self, v: f64, r: f64) -> f64 {
        if r.is_nan() {
            v
        } else {
            (1.0 - self.w) * v + self.w * self.f(r)
        }
    }

    /// The reward of a line from `p0` (the built-in position where its turn started) and `r0` (the
    /// reward before that turn) to `st` at level `level`: without and with the leaf's one hit.
    fn line(&self, st: &State, p0: f64, r0: f64, level: u8) -> (f64, f64) {
        let t = if self.replace { level.saturating_sub(1).max(1) } else { level } as u32;
        let rl = r0 + counted(position(st, 0, self.share) - p0, t, self.discount);
        (rl, rl - if self.onehit { one_hit(st, 0, self.share) } else { 0.0 })
    }
}

/// A hash of a State for the transposition cache (equal States hash equal; positions are compared
/// in full on a match).
fn state_hash(st: &State) -> u64 {
    let mut h = mix(st.turn as u64 | (st.effect_order as u64) << 16 | (st.last_move.0 as u64) << 32, st.active_uid as u64);
    for s in &st.sides {
        h = mix(h, s.active[0] as u64 | (s.pokemon_left as u64) << 8 | (s.nconds as u64) << 16 | (s.mega_spent as u64) << 24);
        for m in &s.mons[..(st.team_n as usize).min(s.mons.len())] {
            h = mix(h, m.hp as u64 | (m.species.0 as u64) << 16 | (m.item.0 as u64) << 32 | (m.last_move_used.0 as u64) << 48);
            let boosts = m.boosts.iter().fold(0u64, |a, &x| a << 4 | (x as u8 & 15) as u64);
            let pp = m.moves.iter().fold(0u64, |a, x| a << 8 | x.pp as u64);
            h = mix(h, boosts ^ pp.rotate_left(29));
        }
    }
    h
}

/// The transposition cache of one world's positions in one call (`cache=1`): by a hash of the State
/// (with, for a leaf that may be searched further, the seed of the step that reached it), the rows
/// asked. A leaf that may be searched further is the same position only with the same State, the
/// same view in full and the same seed (what its search depends on: compared before it is
/// observed); a leaf of the last level and a `between` position, whose only use is the scorer's
/// answer, with the same arrays bit for bit (compared once observed). Either only with the same
/// `between` chain (`prev`) and `parent`: a scorer's window of the position is then the same too.
#[derive(Default)]
struct Cache {
    map: std::collections::HashMap<u64, Vec<u32>>,
}

/// The positions of one call of a scorer's search as they are built: of every world in turn on one
/// thread, or of one world on one of several threads, its row and decision indices then local to it
/// until `join` puts the worlds together.
struct PlayOn {
    obs: crate::observe::ObsArrays,
    pos: Vec<crate::scorer::Position>,
    rows: Vec<cg_engine::sim::Row>,
    scale: (f64, f64),
    /// lines at a finished game, leaves reached through replacements, lines past `MAX_AFTER`, steps
    /// taken
    ended: usize,
    replaced: usize,
    capped: usize,
    steps: u64,
    /// our replace requests inside lines
    between: usize,
    /// keep each leaf's State and view (it may be searched further), by its row
    keep: bool,
    kept: Vec<Option<Box<Kept>>>,
    /// the transposition cache of the world being built (None: `cache=0`) and the positions it
    /// found again (not asked again)
    cache: Option<Cache>,
    hits: usize,
    /// `rewardmix` (None: off), the line being built's start (the built-in position where its turn
    /// started, the reward before it: set by the builders per parent), and per row the reward of
    /// each leaf at a turn (its line's, the one hit taken; NaN: no reward, the row's value kept;
    /// empty with `rewardmix` off)
    mix: Option<Mix>,
    line: (f64, f64),
    rew: Vec<f64>,
}

impl PlayOn {
    fn new(rows: usize, scale: (f64, f64), keep: bool) -> PlayOn {
        PlayOn { obs: crate::observe::ObsArrays::new(rows), pos: Vec::with_capacity(rows), rows: Vec::with_capacity(64), scale, ended: 0, replaced: 0, capped: 0, steps: 0, between: 0, keep, kept: Vec::new(), cache: None, hits: 0, mix: None, line: (0.0, 0.0), rew: Vec::new() }
    }

    /// The row of a leaf kept for a deeper search asked before in this build that is this one (the
    /// same State, view, seed, `between` chain and parent), if any. Row `q` was reached by a line
    /// with the same `between` chain (`prev`, its rows themselves shared only with the same chain)
    /// and the same `parent` as `base`: what a scorer reads beside the arrays (its window).
    fn same_line(&self, q: usize, base: &crate::scorer::Position) -> bool {
        self.pos.get(q).map_or(false, |x| x.prev == base.prev && x.parent == base.parent)
    }

    fn found_kept(&self, h: u64, st: &State, v: &crate::views::Views, seed: u64, base: &crate::scorer::Position) -> Option<usize> {
        let c = self.cache.as_ref()?;
        c.map.get(&h)?.iter().map(|&p| p as usize).find(|&p| self.same_line(p, base) && self.kept.get(p).and_then(|k| k.as_deref()).map_or(false, |k| k.seed == seed && k.st == *st && k.v == *v))
    }

    /// The row asked before in this build whose arrays are those just written at row `p` (not yet
    /// asked) and whose line has the same `between` chain and parent, if any: then row `p` is
    /// cleared for the next position (it is never asked: the batch holds no row for it). With
    /// `rewardmix` a leaf's (`want`, its reward) also only with the same reward bit for bit: the
    /// same arrays need not be the same State.
    fn found_arrays(&mut self, h: u64, p: usize, base: &crate::scorer::Position, want: Option<f64>) -> Option<usize> {
        let q = self.cache.as_ref()?.map.get(&h)?.iter().map(|&q| q as usize).find(|&q| self.same_line(q, base) && self.kept.get(q).map_or(true, |k| k.is_none()) && want.map_or(true, |w| self.rew.get(q).map_or(false, |x| x.to_bits() == w.to_bits())) && crate::scorer::same_entry(&self.obs, q, p))?;
        crate::scorer::clear_entry(&mut self.obs, p);
        Some(q)
    }

    /// Row `p` is in the cache under `h`.
    fn remember(&mut self, h: u64, p: usize) {
        if let Some(c) = self.cache.as_mut() {
            c.map.entry(h).or_default().push(p as u32);
        }
    }

    /// The line from `st` (our view `v`, `after` replacement steps played): a finished game, a leaf
    /// at our next turn request (or where we have no choice), else every pending replacement played
    /// on.
    fn play_on(&mut self, v: crate::views::Views, st: State, after: u8, seed: u64, base: crate::scorer::Position) -> Result<Node, String> {
        let us = 0;
        if st.ended {
            self.ended += 1;
            return Ok(Node::Fixed(crate::scorer::end_value(&st, us, self.scale)));
        }
        let o = st.options();
        let (ours, theirs) = (o[us].kind == Kind::Replace, o[1 - us].kind == Kind::Replace);
        if !ours && !theirs {
            let mut v = v;
            if v.open[us].is_none() {
                // no request of ours (we have no choice): the rows held for one are delivered
                v.seats.flush(us);
            }
            // a leaf searched further depends on the seed that reached it too (compared before it
            // is observed); one of the last level only on its arrays (compared once they are
            // written)
            let line = mix((base.prev as i64 + 1) as u64, (base.parent as i64 + 1) as u64);
            let h = self.cache.as_ref().map(|_| mix(mix(state_hash(&st), line), if self.keep { mix(2, seed) } else { 1 }));
            // `rewardmix`: the line's reward without and with the leaf's one hit
            let rw = self.mix.map(|mx| mx.line(&st, self.line.0, self.line.1, base.level));
            if let Some(q) = h.filter(|_| self.keep).and_then(|h| self.found_kept(h, &st, &v, seed, &base)) {
                self.hits += 1;
                return Ok(Node::Pos(q));
            }
            let p = self.pos.len();
            crate::scorer::observe(&v, &mut self.obs, p)?;
            if let Some(q) = h.filter(|_| !self.keep).and_then(|h| self.found_arrays(h, p, &base, rw.map(|x| x.1))) {
                self.hits += 1;
                return Ok(Node::Pos(q));
            }
            self.pos.push(crate::scorer::Position { after, ..base });
            self.replaced += (after > 0) as usize;
            if let Some(h) = h {
                self.remember(h, p);
            }
            if let Some((_, r)) = rw {
                self.rew.resize(p, f64::NAN);
                self.rew.push(r);
            }
            if self.keep {
                self.kept.resize_with(p, || None);
                self.kept.push(Some(Box::new(Kept { st, v, seed, r: rw.map_or(0.0, |x| x.0) })));
            }
            return Ok(Node::Pos(p));
        }
        if after >= MAX_AFTER {
            self.capped += 1;
            return Ok(Node::Fixed(f64::NAN));
        }
        let mut base = base;
        if ours {
            // our replace request as the environment shows it, before the lines that answer it
            // (asked once per build when the cache finds it again)
            let line = mix((base.prev as i64 + 1) as u64, (base.parent as i64 + 1) as u64);
            let h = self.cache.as_ref().map(|_| mix(mix(state_hash(&st), line), 3));
            let p = self.pos.len();
            crate::scorer::observe(&v, &mut self.obs, p)?;
            let p = match h.and_then(|h| self.found_arrays(h, p, &base, None)) {
                Some(q) => {
                    self.hits += 1;
                    q
                }
                None => {
                    self.pos.push(crate::scorer::Position { between: true, after, ours: base.ours, theirs: base.theirs, ..base });
                    self.between += 1;
                    if let Some(h) = h {
                        self.remember(h, p);
                    }
                    p
                }
            };
            base.prev = p as i32;
        }
        let a_ch = if ours { side_choices(&st, us, None) } else { vec![None] };
        let o_ch = if theirs { side_choices(&st, 1 - us, None) } else { vec![None] };
        let mut rows = Vec::with_capacity(a_ch.len());
        for (ai, &a) in a_ch.iter().enumerate() {
            let mut row = Vec::with_capacity(o_ch.len());
            for (oi, &c) in o_ch.iter().enumerate() {
                let s = mix(seed, 0x7e00 + (ai * 16 + oi) as u64);
                let mut ch = [None, None];
                ch[us] = a;
                ch[1 - us] = c;
                self.steps += 1;
                row.push(match crate::scorer::leaf(&v, &st, ch, s, &mut self.rows) {
                    Err(_) => Node::Fixed(f64::NAN),
                    Ok((s1, v1)) => self.play_on(v1, s1, after + 1, s, base)?,
                });
            }
            rows.push(row);
        }
        Ok(Node::Choose(rows))
    }
}

/// Each world's part of a call built by `f`, in world order, each world on its own PlayOn (`hint`:
/// the rows expected for it), its arrays then cut to its positions (`scorer::shrink`: `join` copies
/// them with no spare room beside): on the pool's threads, or without one in turn up to the first
/// failure. Returns the PlayOns and the results.
fn build_worlds<T: Send>(pool: Option<&crate::pool::Pool>, hint: &[usize], scale: (f64, f64), keep: bool, f: &(dyn Fn(usize, &mut PlayOn) -> Result<T, String> + Sync)) -> (Vec<PlayOn>, Vec<Result<T, String>>) {
    let one = |w: usize| {
        let mut pl = PlayOn::new(hint[w], scale, keep);
        let r = f(w, &mut pl);
        let m = pl.pos.len();
        crate::scorer::shrink(&mut pl.obs, m);
        (pl, r)
    };
    match pool {
        Some(p) if hint.len() > 1 && p.threads() > 1 => par_map(Some(p), hint.len(), &one).into_iter().unzip(),
        _ => {
            let (mut parts, mut out) = (Vec::with_capacity(hint.len()), Vec::with_capacity(hint.len()));
            for w in 0..hint.len() {
                let (pl, r) = one(w);
                let bad = r.is_err();
                parts.push(pl);
                out.push(r);
                if bad {
                    break;
                }
            }
            (parts, out)
        }
    }
}

/// The PlayOns of `build_worlds` as one, in world order: their arrays one after the other (copied
/// side by side on `pool`), their positions with each world's rows moved past the worlds before it
/// (`prev`, and with `roots` `root_index` too), the leaves kept, the counts summed. Also per world
/// the index of its first row in the call (0 for the one world of a call of one). The copy stands
/// beside the parts (cut to their positions by `build_worlds`) only while it is made: twice the
/// arrays at most (`memory_mb`).
fn join(mut parts: Vec<PlayOn>, worlds: usize, roots: bool, pool: Option<&crate::pool::Pool>) -> (PlayOn, Vec<usize>) {
    if parts.len() == 1 {
        let mut pl = parts.pop().unwrap();
        let m = pl.pos.len();
        crate::scorer::truncate(&mut pl.obs, m);
        pl.kept.resize_with(m, || None);
        if pl.mix.is_some() {
            pl.rew.resize(m, f64::NAN);
        }
        return (pl, vec![0; worlds]);
    }
    let firsts: Vec<usize> = parts.iter().scan(0, |a, p| {
        let f = *a;
        *a += p.pos.len();
        Some(f)
    })
    .collect();
    let total: usize = parts.iter().map(|p| p.pos.len()).sum();
    let obs = crate::scorer::concat(&parts.iter().map(|p| (&p.obs, p.pos.len())).collect::<Vec<_>>(), pool);
    let mut pl = PlayOn::new(0, parts[0].scale, parts[0].keep);
    pl.obs = obs;
    pl.mix = parts[0].mix;
    pl.pos.reserve(total);
    pl.kept.reserve(total);
    if pl.mix.is_some() {
        pl.rew.reserve(total);
    }
    for (p, &first) in parts.iter_mut().zip(&firsts) {
        let m = p.pos.len();
        pl.pos.extend(p.pos.drain(..).map(|mut x| {
            if x.prev >= 0 {
                x.prev += first as i32;
            }
            if roots {
                x.root_index += first as u32;
            }
            x
        }));
        let mut k = std::mem::take(&mut p.kept);
        k.resize_with(m, || None);
        pl.kept.extend(k);
        if pl.mix.is_some() {
            let mut r = std::mem::take(&mut p.rew);
            r.resize(m, f64::NAN);
            pl.rew.extend(r);
        }
        pl.ended += p.ended;
        pl.replaced += p.replaced;
        pl.capped += p.capped;
        pl.steps += p.steps;
        pl.between += p.between;
        pl.hits += p.hits;
    }
    (pl, firsts)
}

/// The calls and levels kept by `ScorerTiming` (the latest).
const TIMING_KEEP: usize = 16;

/// With a scorer: its last `TIMING_KEEP` calls (positions, ms in the scorer) and levels built
/// (positions, ms building them), kept across decisions so that a decision's first call can be
/// predicted too (contracts/SCORER.md section 2.1 step 7).
#[derive(Clone, Debug, Default)]
pub struct ScorerTiming {
    calls: std::collections::VecDeque<(usize, f64)>,
    builds: std::collections::VecDeque<(usize, f64)>,
}

impl ScorerTiming {
    fn push(q: &mut std::collections::VecDeque<(usize, f64)>, positions: usize, ms: f64) {
        if positions > 0 && ms.is_finite() && ms >= 0.0 {
            q.push_back((positions, ms));
            if q.len() > TIMING_KEEP {
                q.pop_front();
            }
        }
    }

    /// A call of the scorer as measured.
    pub fn call(&mut self, positions: usize, ms: f64) {
        Self::push(&mut self.calls, positions, ms);
    }

    /// A level built (its positions' steps, events and arrays) as measured.
    pub fn build(&mut self, positions: usize, ms: f64) {
        Self::push(&mut self.builds, positions, ms);
    }

    /// The scorer's (ms per call, ms per position), None before its first call: the least-squares
    /// line through the calls kept, its per-call part held between 0 and the quickest call's ms (0
    /// when every call had the same size), the per-position part what is left of the calls' ms over
    /// their positions.
    pub fn rates(&self) -> Option<(f64, f64)> {
        let n = self.calls.len() as f64;
        if self.calls.is_empty() {
            return None;
        }
        let (sp, st) = self.calls.iter().fold((0.0, 0.0), |(a, b), &(p, t)| (a + p as f64, b + t));
        let (mp, mt) = (sp / n, st / n);
        let var: f64 = self.calls.iter().map(|&(p, _)| (p as f64 - mp).powi(2)).sum();
        let cov: f64 = self.calls.iter().map(|&(p, t)| (p as f64 - mp) * (t - mt)).sum();
        let fit = if var > 0.0 { mt - cov / var * mp } else { 0.0 };
        let least = self.calls.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        let per_call = if fit.is_finite() { fit.clamp(0.0, least) } else { 0.0 };
        Some((per_call, (st - per_call * n) / sp))
    }

    /// ms building a position (the latest levels' ms over their positions); 0 before any.
    pub fn build_rate(&self) -> f64 {
        let (p, t) = self.builds.iter().fold((0usize, 0.0), |(a, b), &(p, t)| (a + p, b + t));
        if p == 0 { 0.0 } else { t / p as f64 }
    }

    /// The scorer's predicted ms for a call of `positions`, None before its first call.
    pub fn predict(&self, positions: f64) -> Option<f64> {
        self.rates().map(|(c, r)| c + r * positions)
    }
}

/// The time budget's safety margin: a tenth of the budget, at least 100 ms, but at most half the
/// budget (so that budgets under 200 ms, for training, can still search deeper).
pub fn budget_margin(budget_ms: u64) -> f64 {
    let b = budget_ms as f64;
    (b / 10.0).max(100f64.min(b / 2.0))
}

/// What the time budget did in a decision (`notes.search.budget`).
#[derive(Clone, Debug, Default)]
pub struct BudgetNote {
    /// the budget (`budget_ms`; 0: no limit)
    pub ms: u64,
    /// the decision's ms as predicted before its last call (elapsed then plus the call's predicted
    /// ms; None when the scorer had not been called before)
    pub predicted_ms: Option<f64>,
    /// how the budget changed the search: "pruned_level_2" (depth 2 searched level 2 with the
    /// depth-3 pruning) or "dropped_level_N" (level N not searched: the depth reached is N - 1);
    /// None: unchanged
    pub cut: Option<String>,
    /// the scorer's ms per position and per call as predicted after the decision
    pub scorer_ms_per_position: Option<f64>,
    pub scorer_ms_per_call: Option<f64>,
    /// the first call (always made) was predicted not to fit in the budget
    pub first_over: bool,
    /// what made `cut` (or left worlds out): "time" (`budget_ms`) or "memory" (`memory_mb`); None:
    /// nothing
    pub cut_reason: Option<String>,
    /// the memory bound (`memory_mb`; 0: none), the search's estimated peak in MiB (its largest
    /// call), and the worlds the bound left out of the first call (the lowest weight first)
    pub memory_mb: u32,
    pub memory_estimated_mb: f64,
    pub worlds_left_out: usize,
    /// the first call (always made, one world at least) was estimated past the memory bound
    pub memory_over: bool,
}

/// What a scorer's search adds to its `Analysis`.
#[derive(Clone, Debug)]
pub struct Scored {
    /// the value of the current position: the worlds' weighted mean of their roots' values
    pub value: Option<f64>,
    /// positions asked (roots and leaves), and leaves not asked because the game was over
    pub positions: usize,
    pub ended: usize,
    /// history positions, leaves reached through replacements played on, lines left out past
    /// `MAX_AFTER`
    pub history: usize,
    pub replaced: usize,
    pub capped: usize,
    /// our replace requests inside lines (`between` positions)
    pub between: usize,
    /// the blend at the root (`blend`)
    pub blend: f64,
    /// the blend below the root (`innerblend`, else `blend`)
    pub innerblend: f64,
    /// `rewardmix` (0: off) and `rewardscale`, and with `rewardmix` above 0 per action the parts of
    /// the final score, the scorer's and the reward's on the scorer's scale (the worlds' weighted
    /// means of `WorldRun::parts`; None where the score is None)
    pub rewardmix: f64,
    pub rewardscale: f64,
    pub parts: Option<Vec<Option<(f64, f64)>>>,
    /// the scorer's value scale (`Scorer::scale`: a lost game, a won one)
    pub scale: (f64, f64),
    /// building the positions' arrays and in the scorer
    pub obs_ms: f64,
    pub scorer_ms: f64,
    /// the scorer's own notes on its last call (JSON text)
    pub notes: Option<String>,
    /// the depth asked for and the depth reached (the calls made: the budget or a frontier with
    /// nothing left to search stops earlier)
    pub depth: u8,
    pub reached: u8,
    pub calls: usize,
    /// positions per call (all kinds), and positions of ours searched one turn further per level
    /// (level 0: the worlds' roots searched deeper; then the leaves of each call)
    pub level_positions: Vec<usize>,
    pub level_expanded: Vec<usize>,
    /// opposing replies kept, summed over the kept actions of every position searched deeper (the
    /// root included), and of them added by the worst-reply guard and by `keepswitches` (switches
    /// their odds did not keep; the guard's own not counted again); their replies left out
    pub replies_kept: usize,
    pub guard_added: usize,
    pub switches_added: usize,
    pub pruned_theirs: usize,
    /// root actions not searched deeper (`rootkeep`), our actions left out below the root
    /// (`keepours`), and our switches `keepourswitches` added below the root
    pub pruned_root: usize,
    pub pruned_ours: usize,
    pub our_switches_added: usize,
    /// root actions searched deeper besides the best `rootkeep`, their depth-1 scores within
    /// `rootmargin` of the best (at most `rootmax` kept in all)
    pub root_margin_added: usize,
    /// positions where our odds were missing and the built-in one-turn worst case ranked our
    /// actions
    pub ours_missing: usize,
    /// the time budget or the memory bound stopped the search (a level dropped; `budget.cut_reason`
    /// says which)
    pub budget_stopped: bool,
    /// what the time budget did
    pub budget: BudgetNote,
    /// per root action: searched to the depth reached (only these can be chosen); all true at depth
    /// 1, and at depth 2 unless the budget pruned level 2
    pub kept: Vec<bool>,
    /// the threads that built this decision's positions: `threads`, at most one per world (1 with
    /// one world)
    pub threads: usize,
    /// the transposition cache on (`cache`), and the positions it found again in a world and call,
    /// not asked again (`positions` + `cache_hits` were reached in all)
    pub cache: bool,
    pub cache_hits: usize,
}

/// A position of ours searched one turn further: its decision index, the reply odds over its
/// opposing choices, and per kept action of ours (its index), per kept reply (its index), the lines
/// of its draws.
struct Exp {
    g: usize,
    p: Vec<f64>,
    rows: Vec<(usize, Vec<(usize, Vec<Node>)>)>,
}

/// Our actions at a searched position: every one our request there allows (actions 0..10, the Mega
/// variants first), or our one forced choice where we are not asked (-1: the engine's auto choice,
/// or none).
fn our_actions(st: &State, v: &crate::views::Views) -> (Vec<i8>, Vec<Option<Choice>>) {
    let us = 0;
    let mut both: Vec<(i8, Option<Choice>)> = Vec::with_capacity(11);
    if v.open[us].is_some() {
        let o = &v.opts[us];
        each_turn_action(o, |a| {
            if let Some(c) = choice_of(o, a) {
                both.push((a as i8, Some(c)));
            }
        });
        both.sort_by_key(|&(a, _)| match a {
            4..=7 => 0,
            0..=3 => 1,
            _ => 2,
        });
    }
    if both.is_empty() {
        both.push((-1, crate::batch::auto_choice(st, us, &st.options()[us])));
    }
    both.into_iter().unzip()
}

/// The built-in position (`position`, `share`) one engine step ahead for our choice `a` against
/// each of `theirs`, one draw each (the seed of their first draw); NaN where the step fails.
fn one_step(st: &State, a: Option<Choice>, theirs: &[Option<Choice>], seed: u64, share: f64, steps: &mut u64) -> Vec<f64> {
    theirs
        .iter()
        .enumerate()
        .map(|(j, &o)| {
            *steps += 1;
            let mut s = *st;
            match s.step([a, o], &mut Seeded::new(mix(seed, (j * 64) as u64))) {
                Ok(_) => position(&s, 0, share),
                Err(_) => f64::NAN,
            }
        })
        .collect()
}

/// The index of the smallest value that is not NaN (ties to the lower index).
fn worst_of(row: &[f64]) -> Option<usize> {
    let mut w: Option<usize> = None;
    for (j, &x) in row.iter().enumerate() {
        if !x.is_nan() && w.map_or(true, |k| x < row[k]) {
            w = Some(j);
        }
    }
    w
}

/// The replies kept by their odds `p`: most likely first (ties to the lower index), until their
/// odds reach `mass` or `most` are kept; at least one. In index order.
pub fn keep_replies(p: &[f64], mass: f64, most: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&x, &y| p[y].partial_cmp(&p[x]).unwrap_or(std::cmp::Ordering::Equal).then(x.cmp(&y)));
    let (mut kept, mut cum) = (Vec::new(), 0.0);
    for j in order {
        if kept.len() >= most.max(1) || (!kept.is_empty() && cum >= mass) {
            break;
        }
        kept.push(j);
        cum += p[j];
    }
    kept.sort();
    kept
}

/// The indices of the `k` largest of `key` (ties to the lower index, NaN last), in index order.
pub fn keep_best(key: &[f64], k: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..key.len()).collect();
    let f = |x: f64| if x.is_nan() { f64::NEG_INFINITY } else { x };
    order.sort_by(|&x, &y| f(key[y]).partial_cmp(&f(key[x])).unwrap().then(x.cmp(&y)));
    order.truncate(k.max(1));
    order.sort();
    order
}

/// A pair's value from its draws' lines: their mean, NaN when one is left out.
fn pair_value(draws: &[Node], vals: &[f64], blend: f64) -> f64 {
    let xs: Vec<f64> = draws.iter().map(|x| x.value(vals, blend)).collect();
    if xs.iter().all(|x| x.is_finite()) {
        xs.iter().sum::<f64>() / xs.len() as f64
    } else {
        f64::NAN
    }
}

/// `rewardmix`: the values `vals` just asked mixed with their rows' rewards `rew` (NaN or missing:
/// none, the value kept), their parts pushed on `sv` (the scorer's value) and `zv` (the reward on
/// the scorer's scale; a value without a reward: the value, in both).
fn mix_values(mx: &Mix, vals: &mut [f64], rew: &[f64], sv: &mut Vec<f64>, zv: &mut Vec<f64>) {
    for (p, v) in vals.iter_mut().enumerate() {
        let r = rew.get(p).copied().unwrap_or(f64::NAN);
        sv.push(*v);
        zv.push(if r.is_nan() { *v } else { mx.f(r) });
        *v = mx.mixed(*v, r);
    }
}

/// `scorer::blended` of the mixed values `m` taken apart: the same choices (those not NaN, the odds
/// `p` renormalised, the first worst), applied to the parts `s` and `z`.
fn blended_parts(m: &[f64], s: &[f64], z: &[f64], p: &[f64], blend: f64) -> Option<(f64, f64)> {
    let ok: Vec<usize> = (0..m.len()).filter(|&j| !m[j].is_nan()).collect();
    if ok.is_empty() {
        return None;
    }
    let w: f64 = ok.iter().map(|&j| p.get(j).copied().unwrap_or(0.0)).sum();
    let mean = |x: &[f64]| if w > 0.0 { ok.iter().map(|&j| p[j] * x[j]).sum::<f64>() / w } else { ok.iter().map(|&j| x[j]).sum::<f64>() / ok.len() as f64 };
    let low = ok.iter().map(|&j| m[j]).fold(f64::INFINITY, f64::min);
    let jw = ok.iter().copied().find(|&j| m[j] == low).unwrap_or(ok[0]);
    Some((blend * mean(s) + (1.0 - blend) * s[jw], blend * mean(z) + (1.0 - blend) * z[jw]))
}

/// `Node::value` taken apart into its parts (`sv`, `zv`; a finished game: its value in both).
fn node_parts(node: &Node, vals: &[f64], sv: &[f64], zv: &[f64], blend: f64) -> (f64, f64) {
    const NONE: (f64, f64) = (f64::NAN, f64::NAN);
    match node {
        Node::Fixed(v) => (*v, *v),
        Node::Pos(p) => {
            if vals[*p].is_finite() {
                (sv[*p], zv[*p])
            } else {
                NONE
            }
        }
        Node::Choose(rows) => {
            let x = node.value(vals, blend);
            if x.is_nan() {
                return NONE;
            }
            rows.iter()
                .find_map(|r| {
                    let vs: Vec<f64> = r.iter().map(|y| y.value(vals, blend)).collect();
                    let ones = vec![1.0; vs.len()];
                    (crate::scorer::blended(&vs, &ones, blend) == Some(x)).then(|| {
                        let (ss, zs): (Vec<f64>, Vec<f64>) = r.iter().map(|y| node_parts(y, vals, sv, zv, blend)).unzip();
                        blended_parts(&vs, &ss, &zs, &ones, blend)
                    })
                })
                .flatten()
                .unwrap_or(NONE)
        }
    }
}

/// `pair_value` taken apart: the mean of its draws' parts, NaN when the pair's value is.
fn pair_parts(draws: &[Node], vals: &[f64], sv: &[f64], zv: &[f64], blend: f64) -> (f64, f64) {
    if pair_value(draws, vals, blend).is_nan() {
        return (f64::NAN, f64::NAN);
    }
    let xs: Vec<(f64, f64)> = draws.iter().map(|x| node_parts(x, vals, sv, zv, blend)).collect();
    let k = xs.len() as f64;
    (xs.iter().map(|x| x.0).sum::<f64>() / k, xs.iter().map(|x| x.1).sum::<f64>() / k)
}

/// `mean_scores` of the worlds' parts: the same weights over the same worlds.
fn mean_parts(per_world: &[Vec<Option<(f64, f64)>>], weights: &[f64], n: usize) -> Vec<Option<(f64, f64)>> {
    (0..n)
        .map(|i| {
            let (mut s, mut z, mut w) = (0.0, 0.0, 0.0);
            for (pw, x) in per_world.iter().zip(weights) {
                if let Some((a, b)) = pw[i] {
                    s += a * x;
                    z += b * x;
                    w += x;
                }
            }
            (w > 0.0).then(|| (s / w, z / w))
        })
        .collect()
}

/// What the builders of a scorer's search read: the draws, the switch mask and the options.
#[derive(Clone, Copy)]
struct Ctx {
    n: usize,
    shown: Option<[bool; TEAM]>,
    share: f64,
    mass: f64,
    keeptheirs: usize,
    keepours: usize,
    /// `keepswitches`, `keepourswitches`, `cache`, `rowsfirst`
    switches: bool,
    our_switches: bool,
    cache: bool,
    rowsfirst: bool,
    /// `rewardmix` above 0 (None: off)
    mix: Option<Mix>,
}

/// A world of a scorer's search: its choices, their actions, the root's decision index, per (i, j,
/// k) the line played on, the world's three as the scorer's truth.
struct Wd {
    theirs: Vec<Option<Choice>>,
    entries: Vec<i8>,
    root: usize,
    at: Vec<Node>,
    team: [MonSpec; 6],
    picks: [u8; TEAM],
}

/// The pruning's counts (`Scored`).
#[derive(Clone, Copy, Debug, Default)]
struct Tally {
    replies_kept: usize,
    guard_added: usize,
    pruned_theirs: usize,
    pruned_ours: usize,
    ours_missing: usize,
    switches_added: usize,
    our_switches_added: usize,
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        self.replies_kept += o.replies_kept;
        self.guard_added += o.guard_added;
        self.pruned_theirs += o.pruned_theirs;
        self.pruned_ours += o.pruned_ours;
        self.ours_missing += o.ours_missing;
        self.switches_added += o.switches_added;
        self.our_switches_added += o.our_switches_added;
    }
}

/// The default of `threads`: the environment variable `CG_LOOKAHEAD_THREADS` (1..=64) when it is
/// set (for harnesses running many players side by side: set it to 1), else the machine's threads
/// less one, at most 8 (at least 1).
pub fn default_threads() -> usize {
    if let Some(t) = std::env::var("CG_LOOKAHEAD_THREADS").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|t| (1..=64).contains(t)) {
        return t;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).clamp(1, 8)
}

/// `f(0..n)` in order, on the pool's threads when there is one (each index run by one thread, the
/// calling thread one of them); a panic is raised again here, the lowest index's.
fn par_map<T: Send>(pool: Option<&crate::pool::Pool>, n: usize, f: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    match pool {
        Some(p) if n > 1 && p.threads() > 1 => {
            let slots: Vec<std::sync::Mutex<Option<std::thread::Result<T>>>> = (0..n).map(|_| std::sync::Mutex::new(None)).collect();
            let next = crate::pool::Chunks::new(n);
            p.run(&|_| {
                while let Some(i) = next.take() {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(i)));
                    *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                }
            });
            slots
                .into_iter()
                .map(|s| match s.into_inner().unwrap_or_else(|e| e.into_inner()).expect("every index is run") {
                    Ok(x) => x,
                    Err(p) => std::panic::resume_unwind(p),
                })
                .collect()
        }
        _ => (0..n).map(f).collect(),
    }
}

/// Keeps the first of each repeated entry (the transposition cache lets a position be reached
/// twice).
fn dedupe(v: &mut Vec<usize>) {
    let mut seen = std::collections::HashSet::with_capacity(v.len());
    v.retain(|g| seen.insert(*g));
}

/// World `w`'s history, root and lines from the root (call 1), added to `pl`.
#[allow(clippy::too_many_arguments)]
fn root_world(cx: &Ctx, b: &Battle, kind: ReqKind, history: &[(ReqKind, Battle)], w: usize, st: &State, ws: u64, world: &World, acts: &[usize], ours: &[Option<Choice>], pl: &mut PlayOn) -> Result<Wd, String> {
    use crate::scorer::{leaf, observe_request, world_team, Position};
    let us = 0;
    let n = cx.n;
    let (team, picks) = world_team(b, &world.guesses())?;
    let theirs = side_choices(st, 1 - us, cx.shown.as_ref());
    let entries = crate::labels::opp_entries(b, st, us, &team, picks, kind == ReqKind::Replace, &theirs);
    pl.cache = cx.cache.then(Cache::default);
    pl.mix = cx.mix;
    if let Some(mx) = cx.mix {
        pl.line = (position(st, us, mx.share), 0.0);
    }
    let root = pl.pos.len() + history.len();
    let base = Position { world: w as u16, root: false, root_index: root as u32, ours: -1, theirs: -1, our_action: -1, their_action: -1, history: false, after: 0, between: false, prev: -1, level: 0, parent: -1 };
    for (hk, hb) in history {
        observe_request(hb, *hk, &team, picks, &mut pl.obs, pl.pos.len());
        pl.pos.push(Position { history: true, ..base });
    }
    observe_request(b, kind, &team, picks, &mut pl.obs, root);
    pl.pos.push(Position { root: true, ..base });
    let root_view = crate::scorer::root_views_in(b, kind, st, &team, picks, cx.rowsfirst);
    let mut at = Vec::with_capacity(ours.len() * theirs.len() * n);
    for (i, &a) in ours.iter().enumerate() {
        for (j, &o) in theirs.iter().enumerate() {
            for k in 0..n {
                let s0 = mix(ws, (j * 64 + k) as u64);
                let mut ch = [None, None];
                ch[us] = a;
                ch[1 - us] = o;
                pl.steps += 1;
                let leaf_base = Position { ours: i as i16, theirs: j as i16, our_action: acts[i] as i8, their_action: entries[j], level: 1, ..base };
                at.push(match leaf(&root_view, st, ch, s0, &mut pl.rows) {
                    Err(_) => Node::Fixed(f64::NAN),
                    Ok((s1, v)) => pl.play_on(v, s1, 0, s0, leaf_base)?,
                });
            }
        }
    }
    // the cache's copies are done with (the hits are counted)
    pl.cache = None;
    Ok(Wd { theirs, entries, root, at, team, picks })
}

/// The opponent's choices kept at a pruned position by their odds `p` (`keep_replies`: `mass`,
/// `keeptheirs`), with `keepswitches` every switch of theirs too; and how many switches that added.
fn kept_theirs(cx: &Ctx, p: &[f64], theirs: &[Option<Choice>]) -> (Vec<usize>, usize) {
    let mut js = keep_replies(p, cx.mass, cx.keeptheirs);
    let before = js.len();
    if cx.switches {
        for (j, c) in theirs.iter().enumerate() {
            if matches!(c, Some(Choice::Switch(_))) && !js.contains(&j) {
                js.push(j);
            }
        }
        js.sort();
    }
    let added = js.len() - before;
    (js, added)
}

/// World `w`'s root searched deeper (`pr`: pruned) for the root actions kept: per action its
/// replies kept (none for an action not kept) and the leaves they lead to.
#[allow(clippy::too_many_arguments)]
fn cut_world(cx: &Ctx, wd: &Wd, st: &State, ws: u64, p: &[f64], ours: &[Option<Choice>], kept_root: &[bool], pr: bool, t: &mut Tally, steps: &mut u64) -> (Vec<Option<Vec<usize>>>, Vec<usize>) {
    let n = cx.n;
    let nb = wd.theirs.len();
    let mut root_keep = vec![None; ours.len()];
    let mut frontier = Vec::new();
    let (common, sw) = if pr { kept_theirs(cx, p, &wd.theirs) } else { ((0..nb).collect(), 0) };
    for i in (0..ours.len()).filter(|&i| kept_root[i]) {
        let mut js = common.clone();
        if pr {
            t.switches_added += sw;
            if let Some(g) = worst_of(&one_step(st, ours[i], &wd.theirs, ws, cx.share, steps)) {
                if !js.contains(&g) {
                    js.push(g);
                    js.sort();
                    t.guard_added += 1;
                }
            }
        }
        t.replies_kept += js.len();
        t.pruned_theirs += nb - js.len();
        for &j in &js {
            wd.at[(i * nb + j) * n..(i * nb + j + 1) * n].iter().for_each(|x| x.leaves(&mut frontier));
        }
        root_keep[i] = Some(js);
    }
    (root_keep, frontier)
}

/// Shared by a level's builders: the budget's check before each position searched further (`fits`
/// given the positions built so far in the level by all of them), the memory bound's (`mem`, always
/// on), and the stop once either fails (`by_mem`: the memory bound's).
struct Stop<'a> {
    on: bool,
    flag: std::sync::atomic::AtomicBool,
    built: std::sync::atomic::AtomicUsize,
    fits: &'a (dyn Fn(usize) -> bool + Sync),
    mem: &'a (dyn Fn(usize) -> bool + Sync),
    by_mem: std::sync::atomic::AtomicBool,
}

impl Stop<'_> {
    fn halt(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        if self.flag.load(Relaxed) {
            return true;
        }
        let k = self.built.load(Relaxed);
        if !(self.mem)(k) {
            self.by_mem.store(true, Relaxed);
            self.flag.store(true, Relaxed);
            return true;
        }
        if self.on && !(self.fits)(k) {
            self.flag.store(true, Relaxed);
            return true;
        }
        false
    }
}

/// The memory bound (`memory_mb`, contracts/SCORER.md section 2.1 step 10), per position asked and
/// kept to the decision's end: its value, odds and our odds, its world, its share of the lines'
/// nodes (bytes).
const HELD_BYTES: f64 = 256.0;
/// Per position of a call beside its arrays while it is built and asked: its `Position`, the
/// scorer's answers (bytes).
const CALL_BYTES: f64 = 256.0;
/// Per leaf kept for a deeper search (`Kept`: its State, our Views and what they hold; measured in
/// env/tests/memory.rs at 15.4 KiB on average and 19.9 KiB at most, with room).
pub const KEPT_BYTES: usize = 24 * 1024;
/// The first call's lines through replacements, unknown before it is built: this share of its
/// pairs' positions allowed for them.
const REPLACE_ROOM: f64 = 1.5;

/// A decision's memory bound in bytes (`cap`; infinite: none), the scorer's bytes per position of a
/// call (`Scorer::position_bytes`) and the share of a call's worlds being built at once (threads
/// over worlds).
#[derive(Clone, Copy, Debug)]
struct Mem {
    cap: f64,
    scorer: f64,
    at_once: f64,
}

impl Mem {
    /// The estimated peak of a call of `n` positions (`keep`: its leaves kept for a deeper search)
    /// after `held` positions asked in the decision, `k_prev` leaves of the call before still kept
    /// (until this call is built): the larger of its building (each world's part growing, up to 3
    /// times its arrays, then the parts copied together: twice the arrays; the earlier leaves kept)
    /// and its asking (the arrays, the scorer's share per position).
    fn need(&self, held: usize, k_prev: usize, n: f64, keep: bool) -> f64 {
        let a = crate::scorer::ARRAY_BYTES as f64;
        let kept = if keep { KEPT_BYTES as f64 } else { 0.0 };
        let build = k_prev as f64 * KEPT_BYTES as f64 + n * (a * (2.0 + self.at_once) + CALL_BYTES + kept);
        let call = n * (a + CALL_BYTES + self.scorer + kept);
        held as f64 * HELD_BYTES + build.max(call)
    }

    fn fits(&self, held: usize, k_prev: usize, n: f64, keep: bool) -> bool {
        self.need(held, k_prev, n, keep) <= self.cap
    }
}

/// What one world's builder made of its part of a level beside its positions: the positions
/// searched further, the counts, the steps of the built-in rankings and the guard, and whether the
/// budget stopped it.
struct LevelOut {
    exps: Vec<Exp>,
    expanded: usize,
    t: Tally,
    steps: u64,
    stopped: bool,
}

/// World `w`'s positions of ours on the frontier (`frontier`, in order) searched one turn further,
/// pruned (`prune`) or not, their positions added to `pl`.
#[allow(clippy::too_many_arguments)]
fn expand_world(cx: &Ctx, w: usize, wd: &Wd, frontier: &[usize], kept_g: &[Option<Box<Kept>>], odds: &[f32], ours_odds: &[f32], gave_g: &[bool], level: u8, prune: bool, stop: &Stop, pl: &mut PlayOn) -> Result<LevelOut, String> {
    use crate::scorer::{leaf, reply_odds, Position, N_OPP};
    let us = 0;
    let n = cx.n;
    let mut out = LevelOut { exps: Vec::new(), expanded: 0, t: Tally::default(), steps: 0, stopped: false };
    pl.cache = cx.cache.then(Cache::default);
    pl.mix = cx.mix;
    for &g in frontier {
        if stop.halt() {
            out.stopped = true;
            break;
        }
        let Some(kp) = kept_g[g].as_deref() else { continue };
        let Kept { st, v, seed, r } = kp;
        if let Some(mx) = cx.mix {
            // its lines go on from its own: their reward starts from its line's
            pl.line = (position(st, us, mx.share), *r);
        }
        let before = pl.pos.len();
        let (acts_n, ours_n) = our_actions(st, v);
        let theirs = side_choices(st, 1 - us, cx.shown.as_ref());
        let entries = crate::labels::opp_entries(v.battle(us), st, us, &wd.team, wd.picks, false, &theirs);
        let p = reply_odds(&odds[g * N_OPP..(g + 1) * N_OPP], &entries);
        let nseed = mix(*seed, 0xd00);
        let nb = theirs.len();
        // one step of each of our actions against each reply, by the built-in position (when
        // needed)
        let mut one: Vec<Option<Vec<f64>>> = vec![None; ours_n.len()];
        let keep_i: Vec<usize> = if !prune || ours_n.len() <= 1 {
            (0..ours_n.len()).collect()
        } else {
            let q = &ours_odds[g * N_OPP..(g + 1) * N_OPP];
            let mine: Vec<f64> = acts_n.iter().map(|&a| usize::try_from(a).ok().and_then(|a| q.get(a)).map(|&x| x as f64).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(0.0)).collect();
            let key = if gave_g[g] && mine.iter().any(|&x| x > 0.0) {
                mine
            } else {
                out.t.ours_missing += 1;
                (0..ours_n.len())
                    .map(|i| {
                        let r = one_step(st, ours_n[i], &theirs, nseed, cx.share, &mut out.steps);
                        let worst = r.iter().copied().filter(|x| !x.is_nan()).fold(f64::INFINITY, f64::min);
                        one[i] = Some(r);
                        if worst.is_finite() { worst } else { f64::NAN }
                    })
                    .collect()
            };
            let mut ki = keep_best(&key, cx.keepours);
            if cx.our_switches {
                // `keepourswitches`: our switches kept as well
                let k0 = ki.len();
                for (i, &a) in acts_n.iter().enumerate() {
                    if a >= 8 && !ki.contains(&i) {
                        ki.push(i);
                    }
                }
                ki.sort();
                out.t.our_switches_added += ki.len() - k0;
            }
            ki
        };
        out.t.pruned_ours += ours_n.len() - keep_i.len();
        let (common, sw) = if prune { kept_theirs(cx, &p, &theirs) } else { ((0..nb).collect(), 0) };
        let mut rows = Vec::with_capacity(keep_i.len());
        for &i in &keep_i {
            let mut js = common.clone();
            if prune {
                out.t.switches_added += sw;
                let r = match one[i].take() {
                    Some(r) => r,
                    None => one_step(st, ours_n[i], &theirs, nseed, cx.share, &mut out.steps),
                };
                if let Some(gj) = worst_of(&r) {
                    if !js.contains(&gj) {
                        js.push(gj);
                        js.sort();
                        out.t.guard_added += 1;
                    }
                }
            }
            out.t.replies_kept += js.len();
            out.t.pruned_theirs += nb - js.len();
            let mut cols = Vec::with_capacity(js.len());
            for &j in &js {
                let mut draws = Vec::with_capacity(n);
                for k in 0..n {
                    let s0 = mix(nseed, (j * 64 + k) as u64);
                    let mut ch = [None, None];
                    ch[us] = ours_n[i];
                    ch[1 - us] = theirs[j];
                    pl.steps += 1;
                    let base = Position { world: w as u16, root: false, root_index: wd.root as u32, ours: i as i16, theirs: j as i16, our_action: acts_n[i], their_action: entries[j], history: false, after: 0, between: false, prev: -1, level, parent: g as i32 };
                    draws.push(match leaf(v, st, ch, s0, &mut pl.rows) {
                        Err(_) => Node::Fixed(f64::NAN),
                        Ok((s1, v1)) => pl.play_on(v1, s1, 0, s0, base)?,
                    });
                }
                cols.push((j, draws));
            }
            rows.push((i, cols));
        }
        out.exps.push(Exp { g, p, rows });
        out.expanded += 1;
        stop.built.fetch_add(pl.pos.len() - before, std::sync::atomic::Ordering::Relaxed);
    }
    pl.cache = None;
    Ok(out)
}

/// What `LookaheadPlayer::analyse` saw: our actions, the opponent's choices and the one-turn matrix
/// of line scores (NaN: the step failed) and State in the first world, each action's final score
/// (the worlds' weighted mean) and the number of worlds; every world in `runs`, the depth and the
/// engine steps taken.
#[derive(Clone, Debug)]
pub struct Analysis {
    /// our actions searched
    pub actions: Vec<usize>,
    /// the opponent's choices in the first world
    pub theirs: Vec<Option<Choice>>,
    /// the first world's one-turn line scores, our action by their choice (NaN: the step failed)
    pub matrix: Vec<Vec<f64>>,
    /// each action's final score, the worlds' weighted mean
    pub scores: Vec<Option<f64>>,
    /// the first world's State
    pub state: State,
    /// the number of worlds
    pub worlds: usize,
    /// every world searched
    pub runs: Vec<WorldRun>,
    /// the depth searched
    pub depth: u8,
    /// engine steps taken
    pub steps: u64,
    /// our actions the rule masks closed (not searched), with the rule
    pub closed: Vec<(usize, crate::masks::Rule)>,
    /// with a scorer
    pub scored: Option<Scored>,
}


impl LookaheadPlayer {
    /// The search's choice, or None when no State can be built or every step failed. The search is
    /// kept for `search_notes`.
    fn search(&mut self, b: &Battle, kind: ReqKind, seed: u64) -> Option<usize> {
        let a = match self.analyse(b, kind, seed) {
            Ok(a) => a,
            Err(e) => {
                self.answered = Some(("fallback", Some(e)));
                return None;
            }
        };
        // with a scorer at depth 3 and up only the root actions searched deeper can be chosen
        let pick = match a.scored.as_ref().map(|s| &s.kept) {
            Some(k) if k.len() == a.scores.len() => best_of(&a.scores.iter().zip(k).map(|(s, &k)| s.filter(|_| k)).collect::<Vec<_>>()),
            _ => best_of(&a.scores),
        }
        .map(|i| a.actions[i]);
        if pick.is_none() {
            self.answered = Some(("fallback", Some("no action was scored (every line left out)".into())));
        }
        self.last = Some(Box::new(Last { an: a, b: *b, kind, ms: 0.0, chosen: pick.unwrap_or(0) }));
        pick
    }

    /// The worlds of a decision and the opponent's switch mask (one world only).
    fn worlds_of(&mut self, b: &Battle) -> (Vec<World>, Option<[bool; TEAM]>) {
        let (worlds, shown) = self.worlds_inner(b);
        // per opposing Pokemon, how its build was made (the furthest from the table over the
        // worlds)
        let mut kind: [Option<(crate::complete::BuildKind, bool)>; 6] = [None; 6];
        for m in worlds.iter().flat_map(|w| w.members.iter()) {
            let k = &mut kind[m.slot as usize % 6];
            *k = Some(k.map_or((m.build, m.topped), |(b0, t0)| (b0.max(m.build), t0 || m.topped)));
        }
        for (k, topped) in kind.iter().flatten() {
            self.fired.hit(R_BUILDS + *k as usize);
            if *topped {
                self.fired.hit(R_TOPPED);
            }
        }
        // per opposing Pokemon, the item rules and checks (Sitrus Berry, Focus Sash, Item Clause)
        // that acted on its candidates
        let mut kinds = [0u32; 6];
        let mut replaced = [false; 6];
        let mut scarf = [false; 6];
        for m in worlds.iter().flat_map(|w| w.members.iter()) {
            kinds[m.slot as usize % 6] |= m.kinds;
            replaced[m.slot as usize % 6] |= m.replaced.is_some();
            scarf[m.slot as usize % 6] |= m.repaired.map_or(false, |r| r.item_changed());
        }
        use crate::worlds::{kind_bit, Exclusion};
        for i in 0..6 {
            for (j, e) in [Exclusion::SitrusBerry, Exclusion::FocusSash, Exclusion::ItemClause].into_iter().enumerate() {
                if kinds[i] & kind_bit(e) != 0 {
                    self.fired.hit(R_EXCL + j);
                }
            }
            if replaced[i] {
                self.fired.hit(R_REPLACED);
            }
            if kinds[i] & kind_bit(Exclusion::Damage) != 0 {
                self.fired.hit(R_DAMAGE);
            }
            if scarf[i] {
                self.fired.hit(R_SPEED_ITEM);
            }
        }
        if worlds.iter().any(|w| w.theirmega.is_some()) {
            self.fired.hit(R_THEIRMEGA);
        }
        for w in &worlds {
            let p = world_problems(b, w);
            debug_assert!(p.is_empty(), "an incomplete build in world {}: {:?}", w.id(), p);
            for _ in 0..p.len() {
                self.fired.hit(R_INCOMPLETE);
            }
        }
        (worlds, shown)
    }

    fn worlds_inner(&mut self, b: &Battle) -> (Vec<World>, Option<[bool; TEAM]>) {
        if self.cfg.worlds < 2 {
            let table = self.table_for(b);
            let w = single_world(b, self.cfg.fill, &table, self.cfg.checks);
            let shown = opponent_three(b, self.cfg.fill).1;
            return (vec![w], Some(shown));
        }
        let table = self.table_for(b);
        let key = mix(b.key, self.cfg.seed);
        let worlds = crate::worlds::worlds_led(b, &table, self.cfg.worlds as usize, self.rates.as_deref(), self.leads.as_deref(), key, self.cfg.fill, &|i| players::view::opp_build(i as usize).is_some(), self.cfg.checks);
        // each fact dropped for a Pokemon, once per decision
        let mut dropped = [0u32; 6];
        let mut speed_dropped = [0u8; 6];
        for m in worlds.iter().flat_map(|w| w.members.iter()) {
            dropped[m.slot as usize % 6] |= m.dropped;
            speed_dropped[m.slot as usize % 6] = speed_dropped[m.slot as usize % 6].max(m.speed_dropped);
        }
        for _ in 0..dropped.iter().map(|d| d.count_ones()).sum::<u32>() + speed_dropped.iter().map(|&d| d as u32).sum::<u32>() {
            self.fired.hit(R_DROPPED);
        }
        // those entered come first in every world: one switch mask serves all
        let shown = (!self.cfg.unseen).then(|| std::array::from_fn(|k| worlds.first().and_then(|w| w.members.get(k)).map_or(false, |m| m.shown)));
        (worlds, shown)
    }

    /// The search in full: our actions, the opponent's choices, the one-turn matrix and the final
    /// scores, per world and over the worlds.
    pub fn analyse(&mut self, b: &Battle, kind: ReqKind, seed: u64) -> Result<Analysis, String> {
        let started = Instant::now();
        let (worlds, shown) = self.worlds_of(b);
        // a world whose State cannot be built is left out; none: the first one's error
        let mut states: Vec<(State, u64, usize)> = Vec::with_capacity(worlds.len());
        let mut err = None;
        for (w, wd) in worlds.iter().enumerate() {
            match state_from_battle(b, kind, 0, &wd.guesses(), &[None; 6], seed) {
                Ok((st, _)) => states.push((st, if w == 0 { seed } else { mix(seed, 0x5000 + w as u64) }, w)),
                Err(e) => err = err.or(Some(e)),
            }
        }
        if states.is_empty() {
            return Err(err.unwrap_or_else(|| "no world".into()));
        }
        if states.len() > 1 {
            self.fired.hit(R_WORLDS);
        }
        let us = 0;
        let mut l = legal(b, kind);
        let closed = crate::masks::closed(&self.cfg.rules, b, kind);
        for (a, _) in &closed {
            l.mask[*a] = false;
        }
        let bo = battle_options(b, if kind == ReqKind::Replace { Kind::Replace } else { Kind::Turn });
        let mut acts: Vec<usize> = Vec::with_capacity(11);
        let mut ours: Vec<Option<Choice>> = Vec::with_capacity(11);
        let mega_only = self.cfg.megaonly && (4..8).any(|i| l.mask[i]);
        each_turn_action(&bo, |a| {
            if l.mask[a as usize] && !(mega_only && a < 4) {
                if let Some(c) = choice_of(&bo, a) {
                    acts.push(a as usize);
                    ours.push(Some(c));
                }
            }
        });
        if !self.cfg.megaonly {
            // Mega variants first: an exact tie (first best, lower index) goes to the Mega one
            let mut both: Vec<(usize, Option<Choice>)> = acts.iter().copied().zip(ours.iter().copied()).collect();
            both.sort_by_key(|&(a, _)| match a {
                4..=7 => 0,
                0..=3 => 1,
                _ => 2,
            });
            acts = both.iter().map(|x| x.0).collect();
            ours = both.iter().map(|x| x.1).collect();
        }
        if ours.is_empty() {
            return Err("no legal action maps to a choice".into());
        }
        if let Some(mut sc) = self.scorer.take() {
            // the scorer is put back whatever happens inside, a panic included
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.scored(b, kind, &worlds, &states, acts, &ours, shown, closed, sc.as_mut(), started)));
            self.scorer = Some(sc);
            return match r {
                Ok(r) => r,
                Err(p) => {
                    self.scorer_counts.hit(S_ERRORS);
                    Err(format!("panic in the search with the scorer: {}", panic_text(&p)))
                }
            };
        }
        let cfg = self.cfg.clone();
        let sr = Search { cfg: &cfg, us, shown, steps: Cell::new(0) };
        let n = cfg.samples as usize;
        let replies = cfg.replies as usize;
        let replace = kind == ReqKind::Replace;
        self.fired.hit(if replace { R_REPLACE } else { R_SEARCH });
        let weights: Vec<f64> = states.iter().map(|(_, _, w)| worlds[*w].weight).collect();
        // per world: the opponent's choices and the one-turn matrix
        let mut runs: Vec<(Vec<Option<Choice>>, Vec<Vec<f64>>)> = Vec::with_capacity(states.len());
        for (st, ws, _) in &states {
            let theirs = side_choices(st, 1 - us, sr.shown.as_ref());
            let m = if replace {
                let d = cfg.depth.saturating_sub(1).max(1);
                sr.matrix(st, &ours, &theirs, n, *ws, 1, &mut |s, _| sr.value(s, 1, d, mix(*ws, 7)))
            } else {
                sr.matrix(st, &ours, &theirs, n, *ws, 1, &mut |s, _| sr.leaf(s))
            };
            runs.push((theirs, m));
        }
        let mut per_world: Vec<Vec<Option<f64>>> = runs.iter().map(|(_, m)| m.iter().map(|r| worst_mean(r, replies)).collect()).collect();
        let mut scores = mean_scores(&per_world, &weights, ours.len());
        if cfg.depth >= 2 && !replace && ours.len() > 1 {
            self.fired.hit(R_DEEP);
            // the best few by the one-turn score, each against its worst few replies, searched
            // deeper
            let order = top(&scores, cfg.width as usize);
            per_world = states.iter().zip(&runs).map(|((st, ws, _), (theirs, m))| sr.deeper(st, &ours, theirs, m, &order, n, *ws, 1, cfg.depth)).collect();
            scores = mean_scores(&per_world, &weights, ours.len());
        }
        let runs: Vec<WorldRun> = states
            .iter()
            .zip(runs)
            .zip(per_world)
            .map(|(((st, _, w), (theirs, matrix)), scores)| {
                let wd = &worlds[*w];
                WorldRun { id: wd.id(), weight: wd.weight, members: wd.members.clone(), theirs, matrix, scores, state: *st, odds: Vec::new(), opp_actions: Vec::new(), value: None, kept: Vec::new(), holders: wd.holders, theirmega: wd.theirmega, parts: None }
            })
            .collect();
        let (theirs, matrix, state) = (runs[0].theirs.clone(), runs[0].matrix.clone(), runs[0].state);
        Ok(Analysis { actions: acts, theirs, matrix, scores, state, worlds: runs.len(), runs, depth: cfg.depth, steps: sr.steps.get(), closed, scored: None })
    }

    /// One call of the scorer: values, opposing odds, our odds and whether it gave them; its notes;
    /// the call's milliseconds. A failed call fails the search (counted unless the caller stopped
    /// it).
    #[allow(clippy::type_complexity)]
    fn ask(&mut self, sc: &mut dyn Scorer, batch: &crate::scorer::Batch) -> Result<(Vec<f32>, Vec<f32>, Vec<f32>, bool, Option<String>, f64), String> {
        use crate::scorer::N_OPP;
        let m = batch.len();
        let t1 = Instant::now();
        let (mut values, mut odds, mut ours) = (vec![0f32; m], vec![0f32; m * N_OPP], vec![0f32; m * N_OPP]);
        self.scorer_counts.hit(S_CALLS);
        let gave = match sc.score_with_ours(batch, &mut values, &mut odds, &mut ours) {
            Ok(g) => g,
            Err(e) => {
                if !sc.interrupted() {
                    self.scorer_counts.hit(S_ERRORS);
                }
                return Err(format!("scorer: {}", e));
            }
        };
        let notes = sc.notes();
        Ok((values, odds, ours, gave, notes, t1.elapsed().as_secs_f64() * 1000.0))
    }

    /// The search with a scorer (contracts/SCORER.md): per world its history, its root and every
    /// (our action, their choice, draw) leaf, played on through replacements to our next turn
    /// request, in the first call; the root's odds onto the world's choices; each action's score in
    /// a world the blend of its odds-weighted and worst values; the worlds' weighted mean. Depth 2
    /// and up: the leaves searched one turn further, all of them at depth 2, pruned from depth 3
    /// (`rootkeep`, `keeptheirs`, `mass`, the worst-reply guard, `keepswitches`, `keepours`,
    /// `keepourswitches`), one call per turn, and the values backed up (contracts/SCORER.md section
    /// 2). The worlds' positions are built side by side on `threads` threads and put together in
    /// world order (the same batches as on one thread); with `cache` a position reached again in a
    /// world and call is asked once (section 2.1).
    #[allow(clippy::too_many_arguments)]
    fn scored(&mut self, b: &Battle, kind: ReqKind, worlds: &[World], states: &[(State, u64, usize)], acts: Vec<usize>, ours: &[Option<Choice>], shown: Option<[bool; TEAM]>, closed: Vec<(usize, crate::masks::Rule)>, sc: &mut dyn Scorer, started: Instant) -> Result<Analysis, String> {
        use crate::scorer::{blended, reply_odds, Batch, N_OPP};
        let n = self.cfg.samples as usize;
        let scale = sc.scale();
        let replace = kind == ReqKind::Replace;
        let depth = self.cfg.depth.clamp(1, MAX_SCORER_DEPTH);
        let prune = depth >= 3;
        self.fired.hit(if replace { R_REPLACE } else { R_SEARCH });
        self.scorer_counts.hit(S_DECISIONS);
        // the pool first (made at the first search: its threads' start is not building), then the
        // clock of the first call's building
        let pool = self.search_pool();
        let pool = pool.as_deref();
        let t0 = Instant::now();
        let history = self.history_of(b, kind, sc.history());
        // `rewardmix` above 0: each line end's value mixed with its line's built-in reward
        let mix_on = (self.cfg.rewardmix > 0.0).then(|| Mix { w: self.cfg.rewardmix, scale_r: self.cfg.rewardscale, share: self.cfg.share, discount: self.cfg.discount, onehit: self.cfg.onehit, mid: 0.5 * (scale.0 + scale.1), half: 0.5 * (scale.1 - scale.0), replace });
        let cx = Ctx { n, shown, share: self.cfg.share, mass: self.cfg.mass, keeptheirs: self.cfg.keeptheirs as usize, keepours: self.cfg.keepours as usize, switches: self.cfg.keepswitches, our_switches: self.cfg.keepourswitches, cache: self.cfg.cache, rowsfirst: self.cfg.rowsfirst, mix: mix_on };
        // call 1, the worlds side by side: per world its history, its root and the root's lines
        let hint: Vec<usize> = states.iter().map(|(st, _, _)| 1 + history.len() + ours.len() * side_choices(st, 1, shown.as_ref()).len() * n).collect();
        // the memory bound (contracts/SCORER.md section 2.1 step 10): the first call's positions
        // are known before it is built but for the lines through replacements (`REPLACE_ROOM`);
        // while it would not fit, worlds are left out, the lowest weight first (ties: the later
        // world first), one world at least
        let cap = if self.cfg.memory_mb == 0 { f64::INFINITY } else { self.cfg.memory_mb as f64 * 1048576.0 };
        let mut mem = Mem { cap, scorer: sc.position_bytes() as f64, at_once: 1.0 };
        let at_once = |k: usize| pool.map_or(1, |p| p.threads()).min(k) as f64 / k.max(1) as f64;
        let leave_order = |states: &[(State, u64, usize)]| -> Vec<usize> {
            let mut o: Vec<usize> = (0..states.len()).collect();
            o.sort_by(|&x, &y| worlds[states[x].2].weight.partial_cmp(&worlds[states[y].2].weight).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x)));
            o
        };
        let mut keep = vec![true; states.len()];
        let mut left = states.len();
        for &w in &leave_order(states) {
            let n: usize = hint.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).sum();
            if left <= 1 || (Mem { at_once: at_once(left), ..mem }).fits(0, 0, n as f64 * REPLACE_ROOM, depth >= 2) {
                break;
            }
            keep[w] = false;
            left -= 1;
        }
        let mut worlds_left_out = states.len() - left;
        let kept_states: Vec<(State, u64, usize)> = states.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
        let kept_hint: Vec<usize> = hint.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
        let (states, hint) = (&kept_states[..], &kept_hint[..]);
        mem.at_once = at_once(states.len());
        // the threads this decision builds on: the pool's, at most one per world (one world: the
        // calling thread alone)
        let threads = if states.len() > 1 { pool.map_or(1, |p| p.threads().min(states.len())) } else { 1 };
        let (mut parts, built) = build_worlds(pool, hint, scale, depth >= 2, &|w, pl| {
            let (st, ws, wi) = &states[w];
            root_world(&cx, b, kind, &history, w, st, *ws, &worlds[*wi], &acts, ours, pl)
        });
        let mut wds: Vec<Wd> = Vec::with_capacity(states.len());
        for r in built {
            wds.push(r?);
        }
        // built, worlds are left out by the same rule while it does not fit after all (its lines
        // through replacements past `REPLACE_ROOM`), the others numbered again in order
        let mut keep = vec![true; parts.len()];
        let mut left = parts.len();
        for &w in &leave_order(states) {
            let n: usize = parts.iter().zip(&keep).filter(|x| *x.1).map(|x| x.0.pos.len()).sum();
            if left <= 1 || mem.fits(0, 0, n as f64, depth >= 2) {
                break;
            }
            keep[w] = false;
            left -= 1;
        }
        let states: Vec<(State, u64, usize)> = states.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
        let states = &states[..];
        if left < keep.len() {
            worlds_left_out += keep.len() - left;
            let mut it = keep.iter();
            parts.retain(|_| *it.next().unwrap());
            let mut it = keep.iter();
            wds.retain(|_| *it.next().unwrap());
            for (w, p) in parts.iter_mut().enumerate() {
                p.pos.iter_mut().for_each(|x| x.world = w as u16);
            }
        }
        // one world that still does not fit is searched all the same (as the time budget's first
        // call)
        let memory_over = !mem.fits(0, 0, parts.iter().map(|p| p.pos.len()).sum::<usize>() as f64, depth >= 2);
        let (pl, firsts) = join(parts, wds.len(), true, pool);
        for (wd, &f) in wds.iter_mut().zip(&firsts) {
            wd.root += f;
            wd.at.iter_mut().for_each(|x| x.shift(f));
        }
        let PlayOn { obs, pos, kept, ended, replaced, capped, mut steps, between, hits: hits1, rew: rew1, .. } = pl;
        let m = pos.len();
        let n_hist = pos.iter().filter(|p| p.history).count();
        // per decision index: its world
        let mut pos_world: Vec<u16> = pos.iter().map(|p| p.world).collect();
        let batch = Batch { battle_key: b.key, turn: b.turn, worlds: states.iter().map(|(_, _, wi)| worlds[*wi].id()).collect(), positions: pos, obs, call: 1, offset: 0, preview: false };
        let mut obs_ms = t0.elapsed().as_secs_f64() * 1000.0;
        // the time budget (contracts/SCORER.md section 2.1 step 7): the decision's clock, the
        // margin kept, the scorer's and the building's times as measured (`ScorerTiming`); with
        // budget 0 nothing is predicted
        let budget = self.cfg.budget_ms;
        let elapsed = move || started.elapsed().as_secs_f64() * 1000.0;
        let margin = budget_margin(budget);
        let fits = |need_ms: f64| budget == 0 || elapsed() + need_ms + margin <= budget as f64;
        let mut bnote = BudgetNote { ms: budget, memory_mb: self.cfg.memory_mb, worlds_left_out, memory_over, ..Default::default() };
        let mut cut_reason: Option<&'static str> = (worlds_left_out > 0).then_some("memory");
        let mut mem_peak = mem.need(0, 0, m as f64, depth >= 2);
        self.timing.build(m, obs_ms);
        // the first call is always made
        if let Some(p) = self.timing.predict(m as f64) {
            bnote.predicted_ms = Some(elapsed() + p);
            bnote.first_over = !fits(p);
        }
        let (values, mut odds, mut ours_odds, gave, mut scorer_notes, mut scorer_ms) = self.ask(sc, &batch)?;
        self.timing.call(m, scorer_ms);
        drop(batch);
        let c = &mut self.scorer_counts.n;
        c[S_POSITIONS] += m as u64;
        c[S_ENDED] += ended as u64;
        c[S_OBS_US] += (obs_ms * 1000.0) as u64;
        c[S_US] += (scorer_ms * 1000.0) as u64;
        c[S_HISTORY] += n_hist as u64;
        c[S_REPLACED] += replaced as u64;
        c[S_CAPPED] += capped as u64;
        c[S_CACHE_HITS] += hits1 as u64;
        let (mut ended, mut replaced, mut capped, mut between, mut hits) = (ended, replaced, capped, between, hits1);
        let blend = self.cfg.blend;
        // below the root (the second turn on) the values are backed up with `innerblend` (section
        // 2.1 step 6)
        let inner = self.cfg.innerblend.unwrap_or(blend);
        let mut vals: Vec<f64> = values.iter().map(|&x| x as f64).collect();
        // `rewardmix`: the line ends' values mixed once asked, beside them their parts (the
        // scorer's, the reward's on its scale), and the call-1 values as mixed (a pair not searched
        // deeper keeps them)
        let (mut sv, mut zv): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        let mut call1: Option<(Vec<f64>, Vec<f64>, Vec<f64>)> = None;
        if let Some(mx) = &mix_on {
            mix_values(mx, &mut vals, &rew1, &mut sv, &mut zv);
            call1 = Some((vals.clone(), sv.clone(), zv.clone()));
        }
        drop(rew1);
        // the depth-1 search: per world the root's odds and each action's score
        let p_root: Vec<Vec<f64>> = wds.iter().map(|wd| reply_odds(&odds[wd.root * N_OPP..(wd.root + 1) * N_OPP], &wd.entries)).collect();
        let matrix_of = |wd: &Wd, vals: &[f64]| -> Vec<Vec<f64>> {
            let nb = wd.theirs.len();
            (0..ours.len()).map(|i| (0..nb).map(|j| pair_value(&wd.at[(i * nb + j) * n..(i * nb + j + 1) * n], vals, blend)).collect()).collect()
        };
        let first: Vec<Vec<Option<f64>>> = wds.iter().zip(&p_root).map(|(wd, p)| matrix_of(wd, &vals).iter().map(|row| blended(row, p, blend)).collect()).collect();
        let weights: Vec<f64> = states.iter().map(|(_, _, wi)| worlds[*wi].weight).collect();
        // deeper: one call per turn
        let mut reached = 1u8;
        let mut kept_root = vec![true; ours.len()];
        let mut root_keep: Vec<Vec<Option<Vec<usize>>>> = vec![vec![None; ours.len()]; wds.len()];
        let (mut level_positions, mut level_expanded) = (vec![m], Vec::new());
        let (mut tally, mut pruned_root, mut root_margin_added, mut budget_stopped) = (Tally::default(), 0usize, 0usize, false);
        let mut cut: Option<String> = None;
        if depth >= 2 {
            let (rootkeep, rootmargin, rootmax) = (self.cfg.rootkeep as usize, self.cfg.rootmargin, self.cfg.rootmax as usize);
            // the root searched deeper, pruned (`pr`) or not: its kept actions, per world and kept
            // action its kept replies, the leaves they lead to, and the counts
            struct RootCut {
                kept_root: Vec<bool>,
                root_keep: Vec<Vec<Option<Vec<usize>>>>,
                frontier: Vec<usize>,
                t: Tally,
                pruned_root: usize,
                margin_added: usize,
            }
            let cut_root = |pr: bool, steps: &mut u64| -> RootCut {
                let mut rc = RootCut { kept_root: vec![true; ours.len()], root_keep: Vec::with_capacity(wds.len()), frontier: Vec::new(), t: Tally::default(), pruned_root: 0, margin_added: 0 };
                if pr {
                    let one = mean_scores(&first, &weights, ours.len());
                    let order = root_order(&one, rootkeep, rootmargin, rootmax);
                    rc.margin_added = order.len().saturating_sub(rootkeep);
                    rc.kept_root = (0..ours.len()).map(|i| order.contains(&i)).collect();
                    rc.pruned_root = ours.len() - order.len();
                }
                let kr = rc.kept_root.clone();
                let per = par_map(pool, wds.len(), &|w| {
                    let (mut t, mut s) = (Tally::default(), 0u64);
                    let (st, ws, _) = &states[w];
                    let (rk, fr) = cut_world(&cx, &wds[w], st, *ws, &p_root[w], ours, &kr, pr, &mut t, &mut s);
                    (rk, fr, t, s)
                });
                for (rk, fr, t, s) in per {
                    rc.root_keep.push(rk);
                    rc.frontier.extend(fr);
                    rc.t.add(&t);
                    *steps += s;
                }
                dedupe(&mut rc.frontier);
                rc
            };
            let rc = cut_root(prune, &mut steps);
            let mut frontier = rc.frontier;
            (kept_root, root_keep) = (rc.kept_root, rc.root_keep);
            (tally, pruned_root, root_margin_added) = (rc.t, rc.pruned_root, rc.margin_added);
            level_expanded.push(wds.len());
            let mut kept_g: Vec<Option<Box<Kept>>> = kept;
            kept_g.resize_with(m, || None);
            let mut gave_g: Vec<bool> = vec![gave; m];
            let mut exps: Vec<Exp> = Vec::new();
            // a level's size before it is built: the frontier positions that can be expanded times
            // the children per expanded position, which is the roots' children in the first call
            // (all of our actions, all of their choices, the draws, the between positions); pruned,
            // that scaled by the share of our actions (`keepours`, with `keepourswitches` our
            // switches too) and of their choices (`keeptheirs` + the guard's 1, with `keepswitches`
            // their switches too) kept at a root, or once a pruned level was built, its children
            // per position it expanded
            let roots_children = (m - n_hist - wds.len()) as f64 / wds.len() as f64;
            let (a_ours, a_theirs) = (ours.len() as f64, wds.iter().map(|wd| wd.theirs.len()).sum::<usize>() as f64 / wds.len() as f64);
            let s_ours = if cx.our_switches { acts.iter().filter(|&&a| a >= 8).count() as f64 } else { 0.0 };
            let s_theirs = if cx.switches { wds.iter().map(|wd| wd.theirs.iter().filter(|c| matches!(c, Some(Choice::Switch(_)))).count()).sum::<usize>() as f64 / wds.len() as f64 } else { 0.0 };
            let pruned_share = (cx.keepours as f64 + s_ours).min(a_ours) / a_ours * ((cx.keeptheirs + 1) as f64 + s_theirs).min(a_theirs) / a_theirs.max(1.0);
            let mut per_expanded: Option<f64> = None;
            let size = |frontier: &[usize], kept_g: &[Option<Box<Kept>>], pr: bool, per_expanded: Option<f64>| -> f64 {
                let k = frontier.iter().filter(|&&g| kept_g[g].is_some()).count() as f64;
                k * match (pr, per_expanded) {
                    (true, Some(x)) => x,
                    (true, None) => roots_children * pruned_share,
                    (false, _) => roots_children,
                }
            };
            'levels: while reached < depth {
                if frontier.is_empty() {
                    break;
                }
                let level = reached + 1;
                let mut lprune = prune;
                // the leaves kept that this level does not search further are done with
                let mut on = vec![false; kept_g.len()];
                frontier.iter().for_each(|&g| on[g] = true);
                kept_g.iter_mut().zip(&on).filter(|(_, &o)| !o).for_each(|(k, _)| *k = None);
                // the memory bound: the level's positions (kept for a deeper search below the last
                // level) beside the positions asked so far and the frontier's leaves, kept until
                // the level is built
                let (held, k_prev, keep_new) = (vals.len(), kept_g.iter().filter(|k| k.is_some()).count(), level < depth);
                let mem_fits = |positions: f64| mem.fits(held, k_prev, positions, keep_new);
                // the level's predicted ms: building its positions and the scorer's call
                let (per_call, per_pos) = self.timing.rates().unwrap_or((0.0, 0.0));
                let build_rate = self.timing.build_rate();
                let level_ms = |positions: f64| positions * (build_rate + per_pos) + per_call;
                // degrading before dropping: depth 2's level 2 searched with the depth-3 pruning
                let degrade = |frontier: &mut Vec<usize>, kept_root: &mut Vec<bool>, root_keep: &mut Vec<Vec<Option<Vec<usize>>>>, steps: &mut u64, kept_g: &[Option<Box<Kept>>]| -> Option<(Tally, usize, usize)> {
                    let rc = cut_root(true, steps);
                    let positions = size(&rc.frontier, kept_g, true, None);
                    if !fits(level_ms(positions)) || !mem_fits(positions) {
                        return None;
                    }
                    *frontier = rc.frontier;
                    (*kept_root, *root_keep) = (rc.kept_root, rc.root_keep);
                    Some((rc.t, rc.pruned_root, rc.margin_added))
                };
                let predicted = size(&frontier, &kept_g, lprune, per_expanded);
                let (time_ok, mem_ok) = (fits(level_ms(predicted)), mem_fits(predicted));
                if !(time_ok && mem_ok) {
                    cut_reason = Some(if mem_ok { "time" } else { "memory" });
                    match (level == 2 && !lprune).then(|| degrade(&mut frontier, &mut kept_root, &mut root_keep, &mut steps, &kept_g)).flatten() {
                        Some((t, pr, ma)) => {
                            (tally, pruned_root, root_margin_added) = (t, pr, ma);
                            lprune = true;
                            cut = Some("pruned_level_2".into());
                        }
                        None => {
                            cut = Some(format!("dropped_level_{}", level));
                            budget_stopped = true;
                            break 'levels;
                        }
                    }
                }
                let tb = Instant::now();
                let offset = vals.len();
                let start = exps.len();
                // the positions built so far would still fit (checked before each position searched
                // further)
                let fits_built = |k: usize| fits(per_call + per_pos * k as f64);
                // built, the worlds side by side, or the building stopped when the positions built
                // would no longer fit (then: pruned at depth 2's level 2 when that fits, else the
                // level dropped, not asked)
                let (parts, new_exps, expanded, t) = loop {
                    let mut by_world: Vec<Vec<usize>> = vec![Vec::new(); wds.len()];
                    for &g in &frontier {
                        by_world[pos_world[g] as usize].push(g);
                    }
                    // the memory bound: the building stops once the positions built so far no
                    // longer fit (then the level, whatever else it held, would not have fit: the
                    // same cut on any number of threads); a level built in full is checked by its
                    // own size below
                    let mem_built = |k: usize| mem_fits(k as f64);
                    let stop = Stop { on: budget > 0, flag: Default::default(), built: Default::default(), fits: &fits_built, mem: &mem_built, by_mem: Default::default() };
                    let hint: Vec<usize> = by_world.iter().map(|f| f.len() * 4).collect();
                    let (parts, outs) = build_worlds(pool, &hint, scale, level < depth, &|w, pl| expand_world(&cx, w, &wds[w], &by_world[w], &kept_g, &odds, &ours_odds, &gave_g, level, lprune, &stop, pl));
                    let mut got: Vec<LevelOut> = Vec::with_capacity(outs.len());
                    let mut stopped = false;
                    for o in outs {
                        match o {
                            Ok(o) => {
                                stopped |= o.stopped;
                                got.push(o);
                            }
                            // the first world's failure in order, unless an earlier world was
                            // stopped
                            Err(e) if !stopped => return Err(e),
                            Err(_) => {}
                        }
                    }
                    let got_steps = got.iter().map(|o| o.steps).sum::<u64>();
                    // cut by the memory bound: stopped by it, or built in full past it (decided by
                    // the level's size alone, so the cut is the same on any number of threads)
                    let mem_cut = stop.by_mem.load(std::sync::atomic::Ordering::Relaxed) || (!stopped && !mem_fits(parts.iter().map(|p| p.pos.len()).sum::<usize>() as f64));
                    if !stopped && !mem_cut {
                        steps += got_steps;
                        let (mut expanded, mut t) = (0usize, Tally::default());
                        let mut new_exps = Vec::with_capacity(got.len());
                        for o in got {
                            expanded += o.expanded;
                            t.add(&o.t);
                            new_exps.push(o.exps);
                        }
                        break (parts, new_exps, expanded, t);
                    }
                    // a time cut counts the steps it took; a memory cut's building is not counted
                    // (how far it got depends on the threads)
                    if !mem_cut {
                        steps += got_steps + parts.iter().map(|p| p.steps).sum::<u64>();
                    }
                    drop(parts);
                    cut_reason = Some(if mem_cut { "memory" } else { "time" });
                    if level == 2 && !lprune {
                        if let Some((t, pr, ma)) = degrade(&mut frontier, &mut kept_root, &mut root_keep, &mut steps, &kept_g) {
                            (tally, pruned_root, root_margin_added) = (t, pr, ma);
                            lprune = true;
                            cut = Some("pruned_level_2".into());
                            continue;
                        }
                    }
                    cut = Some(format!("dropped_level_{}", level));
                    budget_stopped = true;
                    break 'levels;
                };
                tally.add(&t);
                let (pl, firsts) = join(parts, wds.len(), false, pool);
                for (es, &f) in new_exps.into_iter().zip(&firsts) {
                    for mut e in es {
                        for (_, cols) in e.rows.iter_mut() {
                            for (_, d) in cols.iter_mut() {
                                d.iter_mut().for_each(|x| x.shift(offset + f));
                            }
                        }
                        exps.push(e);
                    }
                }
                let PlayOn { obs: obs2, pos, kept: k2, ended: e2, replaced: r2, capped: c2, steps: s2, between: b2, hits: h2, rew: rew2, .. } = pl;
                // the positions searched further are done with
                for &g in &frontier {
                    kept_g[g] = None;
                }
                let m2 = pos.len();
                mem_peak = mem_peak.max(mem.need(held, k_prev, m2 as f64, keep_new));
                level_expanded.push(expanded);
                if expanded > 0 {
                    per_expanded = Some(m2 as f64 / expanded as f64);
                }
                if m2 == 0 {
                    // every line ended the game or was left out: nothing to ask
                    ended += e2;
                    capped += c2;
                    steps += s2;
                    reached = level;
                    frontier.clear();
                    continue;
                }
                pos_world.extend(pos.iter().map(|p| p.world));
                let batch = Batch { battle_key: b.key, turn: b.turn, worlds: states.iter().map(|(_, _, wi)| worlds[*wi].id()).collect(), positions: pos, obs: obs2, call: level, offset: offset as u32, preview: false };
                let build_ms = tb.elapsed().as_secs_f64() * 1000.0;
                self.timing.build(m2, build_ms);
                bnote.predicted_ms = Some(elapsed() + per_call + per_pos * m2 as f64);
                let (v2, o2, q2, gave2, notes2, ms2) = self.ask(sc, &batch)?;
                self.timing.call(m2, ms2);
                drop(batch);
                let c = &mut self.scorer_counts.n;
                c[S_POSITIONS] += m2 as u64;
                c[S_ENDED] += e2 as u64;
                c[S_OBS_US] += (build_ms * 1000.0) as u64;
                c[S_US] += (ms2 * 1000.0) as u64;
                c[S_REPLACED] += r2 as u64;
                c[S_CAPPED] += c2 as u64;
                c[S_CACHE_HITS] += h2 as u64;
                obs_ms += build_ms;
                scorer_ms += ms2;
                scorer_notes = notes2.or(scorer_notes);
                ended += e2;
                replaced += r2;
                capped += c2;
                between += b2;
                steps += s2;
                hits += h2;
                vals.extend(v2.iter().map(|&x| x as f64));
                if let Some(mx) = &mix_on {
                    mix_values(mx, &mut vals[offset..], &rew2, &mut sv, &mut zv);
                }
                odds.extend_from_slice(&o2);
                ours_odds.extend_from_slice(&q2);
                gave_g.extend(std::iter::repeat(gave2).take(m2));
                let mut k2 = k2;
                k2.resize_with(m2, || None);
                kept_g.extend(k2);
                level_positions.push(m2);
                reached = level;
                // the next frontier: every leaf this call asked (once)
                frontier.clear();
                if reached < depth {
                    for e in &exps[start..] {
                        for (_, cols) in &e.rows {
                            for (_, d) in cols {
                                d.iter().for_each(|x| x.leaves(&mut frontier));
                            }
                        }
                    }
                    dedupe(&mut frontier);
                }
            }
            // the values backed up, deepest first: a position's value is its best kept action's
            // score, each action's the blend `innerblend` over its kept replies (the positions of
            // ours below the root)
            for e in exps.iter().rev() {
                let mut best: Option<f64> = None;
                for (_, cols) in &e.rows {
                    let row: Vec<f64> = cols.iter().map(|(_, d)| pair_value(d, &vals, inner)).collect();
                    let pk: Vec<f64> = cols.iter().map(|(j, _)| e.p[*j]).collect();
                    if let Some(s) = blended(&row, &pk, inner) {
                        best = Some(best.map_or(s, |x: f64| x.max(s)));
                    }
                }
                if let Some(x) = best {
                    vals[e.g] = x;
                    if mix_on.is_some() {
                        // its parts: those of the first kept action whose score is the best
                        let (s, z) = e
                            .rows
                            .iter()
                            .find_map(|(_, cols)| {
                                let row: Vec<f64> = cols.iter().map(|(_, d)| pair_value(d, &vals, inner)).collect();
                                let pk: Vec<f64> = cols.iter().map(|(j, _)| e.p[*j]).collect();
                                (blended(&row, &pk, inner) == Some(x)).then(|| {
                                    let (ss, zs): (Vec<f64>, Vec<f64>) = cols.iter().map(|(_, d)| pair_parts(d, &vals, &sv, &zv, inner)).unzip();
                                    blended_parts(&row, &ss, &zs, &pk, inner)
                                })
                            })
                            .flatten()
                            .unwrap_or((f64::NAN, f64::NAN));
                        (sv[e.g], zv[e.g]) = (s, z);
                    }
                }
            }
            self.scorer_counts.n[S_EXPANDED] += level_expanded.iter().skip(1).sum::<usize>() as u64;
            if reached < 2 {
                // nothing searched deeper: the depth-1 search stands
                kept_root = vec![true; ours.len()];
                root_keep = vec![vec![None; ours.len()]; wds.len()];
            }
        }
        if let Some((c, r)) = self.timing.rates() {
            bnote.scorer_ms_per_call = Some(c);
            bnote.scorer_ms_per_position = Some(r);
        }
        bnote.cut = cut;
        bnote.cut_reason = cut_reason.map(String::from);
        bnote.memory_estimated_mb = mem_peak / 1048576.0;
        let c = &mut self.scorer_counts.n;
        c[S_MEMORY] += (cut_reason == Some("memory")) as u64;
        c[S_LEVELS] += reached as u64;
        c[S_GUARD] += tally.guard_added as u64;
        c[S_OURS_MISSING] += tally.ours_missing as u64;
        c[S_BUDGET] += bnote.cut.is_some() as u64;
        let mut runs: Vec<WorldRun> = Vec::with_capacity(wds.len());
        // the call-1 values: a pair not searched deeper keeps them (with the cache its position may
        // be one that another line searched deeper) (with `rewardmix` as mixed, and their parts)
        let (vals1, sv1, zv1) = match call1 {
            Some(c) => c,
            None => (values.iter().map(|&x| x as f64).collect(), Vec::new(), Vec::new()),
        };
        let mut world_parts: Vec<Vec<Option<(f64, f64)>>> = Vec::new();
        for (w, ((st, _, wi), wd)) in states.iter().zip(wds).enumerate() {
            let p = p_root[w].clone();
            // a pair's value: the mean over its draws (NaN when one is left out), backed up where
            // it was searched deeper
            let deep = matrix_of(&wd, &vals);
            let one = if reached >= 2 { matrix_of(&wd, &vals1) } else { Vec::new() };
            let searched = |i: usize, j: usize| reached >= 2 && kept_root[i] && root_keep[w][i].as_ref().map_or(false, |js| js.contains(&j));
            let matrix: Vec<Vec<f64>> = if reached >= 2 { deep.iter().enumerate().map(|(i, row)| row.iter().enumerate().map(|(j, &x)| if searched(i, j) { x } else { one[i][j] }).collect()).collect() } else { deep };
            let scores: Vec<Option<f64>> = (0..ours.len())
                .map(|i| match (&root_keep[w][i], reached >= 2 && kept_root[i]) {
                    (Some(js), true) => {
                        let row: Vec<f64> = js.iter().map(|&j| matrix[i][j]).collect();
                        let pk: Vec<f64> = js.iter().map(|&j| p[j]).collect();
                        blended(&row, &pk, blend)
                    }
                    _ if reached >= 2 => first[w][i],
                    _ => blended(&matrix[i], &p, blend),
                })
                .collect();
            // `rewardmix`: each score's parts, the same choices made on the parts (the decision
            // unchanged)
            let parts: Option<Vec<Option<(f64, f64)>>> = mix_on.map(|_| {
                let nb = wd.theirs.len();
                let at = |i: usize, j: usize| &wd.at[(i * nb + j) * n..(i * nb + j + 1) * n];
                let pair = |i: usize, j: usize| if reached < 2 || searched(i, j) { pair_parts(at(i, j), &vals, &sv, &zv, blend) } else { pair_parts(at(i, j), &vals1, &sv1, &zv1, blend) };
                (0..ours.len())
                    .map(|i| match (&root_keep[w][i], reached >= 2 && kept_root[i]) {
                        (Some(js), true) => {
                            let row: Vec<f64> = js.iter().map(|&j| matrix[i][j]).collect();
                            let (ss, zs): (Vec<f64>, Vec<f64>) = js.iter().map(|&j| pair(i, j)).unzip();
                            let pk: Vec<f64> = js.iter().map(|&j| p[j]).collect();
                            blended_parts(&row, &ss, &zs, &pk, blend)
                        }
                        _ if reached >= 2 => {
                            let (ss, zs): (Vec<f64>, Vec<f64>) = (0..nb).map(|j| pair_parts(at(i, j), &vals1, &sv1, &zv1, blend)).unzip();
                            blended_parts(&one[i], &ss, &zs, &p, blend)
                        }
                        _ => {
                            let (ss, zs): (Vec<f64>, Vec<f64>) = (0..nb).map(|j| pair(i, j)).unzip();
                            blended_parts(&matrix[i], &ss, &zs, &p, blend)
                        }
                    })
                    .collect()
            });
            let wd_ = &worlds[*wi];
            let rv = values[wd.root] as f64;
            let kept = if reached >= 2 { root_keep[w].clone() } else { Vec::new() };
            if let Some(pt) = &parts {
                world_parts.push(pt.clone());
            }
            runs.push(WorldRun { id: wd_.id(), weight: wd_.weight, members: wd_.members.clone(), theirs: wd.theirs, matrix, scores, state: *st, odds: p, opp_actions: wd.entries, value: rv.is_finite().then_some(rv), kept, holders: wd_.holders, theirmega: wd_.theirmega, parts });
        }
        let per_world: Vec<Vec<Option<f64>>> = runs.iter().map(|r| r.scores.clone()).collect();
        let scores = mean_scores(&per_world, &weights, ours.len());
        let parts = mix_on.map(|_| mean_parts(&world_parts, &weights, ours.len()));
        let (mut sum, mut wsum) = (0.0, 0.0);
        for r in &runs {
            if let Some(v) = r.value {
                sum += v * r.weight;
                wsum += r.weight;
            }
        }
        let positions: usize = level_positions.iter().sum();
        let scored = Scored {
            value: (wsum > 0.0).then(|| sum / wsum),
            positions,
            history: n_hist,
            between,
            replaced,
            capped,
            ended,
            blend,
            innerblend: inner,
            rewardmix: mix_on.map_or(0.0, |mx| mx.w),
            rewardscale: self.cfg.rewardscale,
            parts,
            scale,
            obs_ms,
            scorer_ms,
            notes: scorer_notes,
            depth,
            reached,
            calls: level_positions.len(),
            level_positions,
            level_expanded,
            replies_kept: tally.replies_kept,
            guard_added: tally.guard_added,
            switches_added: tally.switches_added,
            pruned_theirs: tally.pruned_theirs,
            pruned_root,
            pruned_ours: tally.pruned_ours,
            our_switches_added: tally.our_switches_added,
            root_margin_added,
            ours_missing: tally.ours_missing,
            budget_stopped,
            budget: bnote,
            kept: kept_root,
            threads,
            cache: self.cfg.cache,
            cache_hits: hits,
        };
        let (theirs, matrix, state) = (runs[0].theirs.clone(), runs[0].matrix.clone(), runs[0].state);
        Ok(Analysis { actions: acts, theirs, matrix, scores, state, worlds: runs.len(), runs, depth: reached, steps, closed, scored: Some(scored) })
    }

    /// Our earlier requests in this battle wanted before a root (at most `n`, oldest first): the
    /// stored ones before the request `b` itself.
    fn history_of(&self, b: &Battle, kind: ReqKind, n: usize) -> Vec<(ReqKind, Battle)> {
        let Some((_, v)) = self.requests.get(&store_key(b)).filter(|_| n > 0) else { return Vec::new() };
        let end = v.iter().position(|(k, x)| *k == kind && x == b).unwrap_or(v.len());
        v[end.saturating_sub(n)..end].to_vec()
    }

    /// Stores our request `b` (`kind`) for the scorer's history (only with a scorer that wants
    /// one): each request of ours once, in order, per battle and side (`store_key`). A request
    /// equal to a stored one (a resend, a replay, the same game played again) cuts the entry back
    /// to it, so what follows is stored again in order; a request of an earlier turn than the last
    /// stored one starts the entry afresh; a request asked again after a refusal replaces the one
    /// it repeats. At most `MAX_BATTLES` entries are kept, the least recently used dropped.
    pub fn record(&mut self, b: &Battle, kind: ReqKind) {
        if self.scorer.as_ref().map_or(true, |s| s.history() == 0) || b.result.is_some() {
            return;
        }
        self.tick += 1;
        let tick = self.tick;
        let key = store_key(b);
        if !self.requests.contains_key(&key) && self.requests.len() >= MAX_BATTLES {
            if let Some(old) = self.requests.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| *k) {
                self.requests.remove(&old);
            }
        }
        let e = self.requests.entry(key).or_insert_with(|| (tick, Vec::new()));
        e.0 = tick;
        let v = &mut e.1;
        if let Some(i) = v.iter().position(|(k, x)| *k == kind && x == b) {
            v.truncate(i + 1);
            return;
        }
        if v.last().map_or(false, |(_, last)| b.turn < last.turn) {
            v.clear();
        }
        if let Some((k, last)) = v.last() {
            let more = (0..last.refused.len()).all(|i| !last.refused[i] || b.refused[i]) && last.refused != b.refused;
            if *k == kind && last.turn == b.turn && more {
                v.pop();
            }
        }
        v.push((kind, *b));
    }

    /// Drops the stored requests of every battle and the last decision's notes.
    pub fn forget(&mut self) {
        self.requests.clear();
        self.last = None;
        self.answered = None;
        self.preview_notes = None;
    }

    /// Why max damage answered the last decision (`fallback`), None when it did not.
    pub fn fallback_reason(&self) -> Option<&str> {
        match &self.answered {
            Some(("fallback", why)) => Some(why.as_deref().unwrap_or("fallback")),
            _ => None,
        }
    }

    /// Our stored requests of the battle and side of `b` (the scorer's history store).
    pub fn requests(&self, b: &Battle) -> usize {
        self.requests.get(&store_key(b)).map_or(0, |(_, v)| v.len())
    }

    /// The last decision's search as JSON (`notes.search` of a live reply, contracts/LIVE.md
    /// section 3).
    fn notes_json(&self) -> Option<Json> {
        if let Some(p) = &self.preview_notes {
            return Some(p.clone());
        }
        let Some(last) = self.last.as_ref() else {
            // with a scorer every reply says who answered, also when no search ran
            let (by, why) = self.answered.as_ref().filter(|_| self.scorer.is_some())?;
            let mut o = Json::obj();
            o.set("answered_by", *by);
            o.set("reason", why.as_deref().map_or(Json::Null, |w| Json::from(short(w))));
            return Some(o);
        };
        let an = &last.an;
        let l = legal(&last.b, last.kind);
        let score = |s: Option<f64>| s.filter(|x| x.is_finite()).map_or(Json::Null, Json::from);
        let mut o = Json::obj();
        o.set("ms", (last.ms * 100.0).round() / 100.0);
        o.set("steps", an.steps as f64);
        o.set("depth", an.depth as i64);
        o.set("world_count", an.worlds as i64);
        // `rewardmix` above 0: a score's parts, the scorer's and the reward's on its scale (null
        // where the score is)
        let part = |s: Option<f64>, pt: Option<(f64, f64)>, k: usize| score(pt.filter(|_| s.map_or(false, |x| x.is_finite())).map(|x| if k == 0 { x.0 } else { x.1 }));
        let parts = an.scored.as_ref().and_then(|sd| sd.parts.as_ref());
        let acts: Vec<Json> = an
            .actions
            .iter()
            .zip(&an.scores)
            .enumerate()
            .map(|(i, (&a, &s))| {
                let mut x = Json::obj();
                x.set("action", a as i64);
                x.set("order", battle::order_for(&last.b, &l, a).map_or(Json::Null, |o| o.to_json()));
                x.set("score", score(s));
                if let Some(pt) = parts {
                    let q = pt.get(i).copied().flatten();
                    x.set("score_scorer", part(s, q, 0));
                    x.set("score_reward", part(s, q, 1));
                }
                x
            })
            .collect();
        o.set("actions", acts);
        o.set("chosen", last.chosen as i64);
        let closed: Vec<Json> = an
            .closed
            .iter()
            .map(|&(a, r)| {
                let mut x = Json::obj();
                x.set("action", a as i64);
                x.set("rule", r.name());
                x
            })
            .collect();
        o.set("closed", closed);
        let opp = &last.b.sides[1];
        let mega_notes = self.cfg.checks.theirmega < 1.0 && self.cfg.worlds >= 2;
        let worlds: Vec<Json> = an
            .runs
            .iter()
            .map(|r| {
                let mut w = Json::obj();
                w.set("id", r.id.as_str());
                w.set("weight", r.weight);
                let three: Vec<Json> = r.members.iter().map(|m| member_json(opp, m)).collect();
                w.set("three", three);
                // `theirmega` below 1: the world's Mega Stone holders, and whether its weight was
                // multiplied (null: the rule did not act on this decision's worlds)
                if mega_notes {
                    w.set("holders", r.holders as i64);
                    w.set("theirmega", r.theirmega.map_or(Json::Null, Json::from));
                }
                w.set("theirs", r.theirs.iter().map(|c| their_order(&r.state, 1, *c)).collect::<Vec<_>>());
                w.set("matrix", r.matrix.iter().map(|row| Json::from(row.iter().map(|&v| score(Some(v))).collect::<Vec<_>>())).collect::<Vec<_>>());
                w.set("scores", r.scores.iter().map(|&s| score(s)).collect::<Vec<_>>());
                if let Some(pt) = &r.parts {
                    for (k, key) in ["scores_scorer", "scores_reward"].into_iter().enumerate() {
                        w.set(key, r.scores.iter().enumerate().map(|(i, &s)| part(s, pt.get(i).copied().flatten(), k)).collect::<Vec<_>>());
                    }
                }
                if an.scored.is_some() {
                    w.set("odds", r.odds.iter().map(|&p| Json::from(p)).collect::<Vec<_>>());
                    w.set("opp_actions", r.opp_actions.iter().map(|&e| Json::from(e as i64)).collect::<Vec<_>>());
                    w.set("value", score(r.value));
                    if !r.kept.is_empty() {
                        w.set("kept", r.kept.iter().map(|k| k.as_ref().map_or(Json::Null, |js| Json::from(js.iter().map(|&j| Json::from(j as i64)).collect::<Vec<_>>()))).collect::<Vec<_>>());
                    }
                }
                w
            })
            .collect();
        o.set("worlds", worlds);
        o.set("table", self.table_json());
        if self.cfg.worlds >= 2 {
            o.set("item_shares", self.item_shares_json(&last.b, an));
        }
        if self.scorer.is_some() {
            let (by, why) = self.answered.clone().unwrap_or(("scorer", None));
            o.set("answered_by", by);
            o.set("reason", why.as_deref().map_or(Json::Null, |w| Json::from(short(w))));
        }
        if let Some(sd) = &an.scored {
            let mut x = Json::obj();
            x.set("value", score(sd.value));
            x.set("scale", vec![Json::from(sd.scale.0), Json::from(sd.scale.1)]);
            x.set("blend", sd.blend);
            x.set("innerblend", sd.innerblend);
            if sd.rewardmix > 0.0 {
                x.set("rewardmix", sd.rewardmix);
                x.set("rewardscale", sd.rewardscale);
            }
            x.set("positions", sd.positions as i64);
            x.set("history", sd.history as i64);
            x.set("between", sd.between as i64);
            x.set("replaced", sd.replaced as i64);
            x.set("capped", sd.capped as i64);
            x.set("ended", sd.ended as i64);
            if let Some(j) = sd.notes.as_deref().and_then(|t| Json::parse(t).ok()) {
                x.set("notes", j);
            }
            x.set("obs_ms", (sd.obs_ms * 100.0).round() / 100.0);
            x.set("scorer_ms", (sd.scorer_ms * 100.0).round() / 100.0);
            let ints = |v: &[usize]| Json::from(v.iter().map(|&k| Json::from(k as i64)).collect::<Vec<_>>());
            x.set("depth", sd.depth as i64);
            x.set("depth_reached", sd.reached as i64);
            x.set("calls", sd.calls as i64);
            x.set("level_positions", ints(&sd.level_positions));
            x.set("level_expanded", ints(&sd.level_expanded));
            x.set("replies_kept", sd.replies_kept as i64);
            x.set("guard_added", sd.guard_added as i64);
            x.set("switches_added", sd.switches_added as i64);
            x.set("pruned_theirs", sd.pruned_theirs as i64);
            x.set("pruned_root", sd.pruned_root as i64);
            x.set("pruned_ours", sd.pruned_ours as i64);
            x.set("our_switches_added", sd.our_switches_added as i64);
            x.set("root_margin_added", sd.root_margin_added as i64);
            x.set("threads", sd.threads as i64);
            x.set("ours_missing", sd.ours_missing as i64);
            x.set("budget_stopped", sd.budget_stopped);
            x.set("kept", sd.kept.iter().map(|&k| Json::from(k)).collect::<Vec<_>>());
            o.set("scorer", x);
            // what the time budget did (contracts/SCORER.md section 2.1 step 7)
            let bn = &sd.budget;
            let r2 = |x: Option<f64>| x.filter(|v| v.is_finite()).map_or(Json::Null, |v| Json::from((v * 100.0).round() / 100.0));
            let mut y = Json::obj();
            y.set("ms", bn.ms as f64);
            y.set("predicted_ms", r2(bn.predicted_ms));
            y.set("cut", bn.cut.as_deref().map_or(Json::Null, Json::from));
            y.set("scorer_ms_per_position", bn.scorer_ms_per_position.filter(|v| v.is_finite()).map_or(Json::Null, |v| Json::from((v * 1e4).round() / 1e4)));
            y.set("scorer_ms_per_call", r2(bn.scorer_ms_per_call));
            y.set("first_over", bn.first_over);
            y.set("cut_reason", bn.cut_reason.as_deref().map_or(Json::Null, Json::from));
            y.set("memory_mb", bn.memory_mb as i64);
            y.set("memory_estimated_mb", (bn.memory_estimated_mb * 10.0).round() / 10.0);
            y.set("worlds_left_out", bn.worlds_left_out as i64);
            y.set("memory_over", bn.memory_over);
            o.set("budget", y);
            // the transposition cache (contracts/SCORER.md section 2.1)
            let mut z = Json::obj();
            z.set("on", sd.cache);
            z.set("positions_unique", sd.positions as i64);
            z.set("positions_total", (sd.positions + sd.cache_hits) as i64);
            z.set("hits", sd.cache_hits as i64);
            o.set("cache", z);
        }
        Some(o)
    }

    /// What the build table was made from (`sets::TableInfo`): `{"from", "teams" or "sightings",
    /// "dated", "first", "last"}`, and `"filter"` when one is set.
    fn table_json(&self) -> Json {
        let table = self.table.clone().unwrap_or_else(|| crate::sets::default_builds_seen(&self.cfg.filter, self.cfg.seenweight));
        let i = &table.info;
        let mut x = Json::obj();
        x.set("from", i.from);
        x.set(if i.sightings { "sightings" } else { "teams" }, i.n as f64);
        x.set("dated", i.dated as f64);
        x.set("first", i.first.as_deref().map_or(Json::Null, Json::from));
        x.set("last", i.last.as_deref().map_or(Json::Null, Json::from));
        if !i.filter.is_none() {
            x.set("filter", i.filter.describe());
        }
        // live sightings: the weight of one, null when a builds file is the table (it
        // ignores the option), and the brought members counted on top of the teams
        x.set("seenweight", if i.from == "builds" { Json::Null } else { Json::from(self.cfg.seenweight) });
        x.set("seen", i.seen as f64);
        x
    }

    /// Per opposing Pokemon whose builds were drawn, its item shares across the decision's worlds
    /// next to the table's (`worlds::item_shares`): `[{"mon", "slot", "items": [[item, worlds,
    /// table], ...]}]`, shares rounded to three decimals ("" no item).
    fn item_shares_json(&self, b: &Battle, an: &Analysis) -> Json {
        let table = self.table.clone().unwrap_or_else(|| crate::sets::default_builds_seen(&self.cfg.filter, self.cfg.seenweight));
        let given: Vec<u8> = an.runs.iter().flat_map(|r| r.members.iter()).filter(|m| m.build == crate::complete::BuildKind::Given).map(|m| m.slot).collect();
        let ws: Vec<(f64, &[Member])> = an.runs.iter().map(|r| (r.weight, &r.members[..])).collect();
        let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
        crate::worlds::item_shares(b, &table, &ws, &|i| given.contains(&i), self.cfg.checks)
            .into_iter()
            .map(|(slot, rows)| {
                let mon = &b.sides[1].team[slot as usize];
                let mut x = Json::obj();
                x.set("mon", mon.species.or(mon.preview).map_or(Json::Null, |s| Json::from(s.id())));
                x.set("slot", slot as i64);
                x.set("items", rows.iter().map(|&(it, w, t)| Json::from(vec![Json::from(if it.is_none() { "" } else { it.id() }), Json::from(r3(w)), Json::from(r3(t))])).collect::<Vec<_>>());
                x
            })
            .collect::<Vec<_>>()
            .into()
    }

    /// Team preview: the three whose best answer to each of the six shown is best in the worst case
    /// (then on average), lead first: the member with the best worst case.
    fn preview(&mut self, b: &Battle) -> [u8; 3] {
        let n = (b.n_own as usize).clamp(1, 6);
        let opp: Vec<u8> = (0..6u8).filter(|&j| b.sides[1].team[j as usize].preview.or(b.sides[1].team[j as usize].species).is_some()).collect();
        if n < 3 {
            return players::max_damage::preview_picks(b);
        }
        let stones: Vec<bool> = (0..n).map(|i| holds_stone(b, i)).collect();
        let holders = stones.iter().filter(|x| **x).count();
        // a three with exactly one holder needs one holder and two others
        let one_mega = self.cfg.onemega && holders >= 1 && n - holders >= 2;
        if opp.is_empty() {
            let mut set = players::max_damage::preview_picks(b);
            if one_mega {
                one_stone(&mut set, &stones);
            }
            lead_first(b, &mut set, &self.cfg.lead);
            return set;
        }
        self.est.reset(b);
        let p = HeuristicParams::default();
        let mut mu = [[0f32; 6]; 6];
        for i in 0..n {
            for &j in &opp {
                mu[i][j as usize] = matchup(b, &mut self.est, Who { side: Side::Own, slot: i as u8 }, Who { side: Side::Opp, slot: j }, &p);
            }
        }
        let mut best: Option<((f32, f32), [u8; 3])> = None;
        for x in 0..n {
            for y in x + 1..n {
                for z in y + 1..n {
                    let set = [x, y, z];
                    if one_mega && set.iter().filter(|&&i| stones[i]).count() != 1 {
                        continue;
                    }
                    let ans: Vec<f32> = opp.iter().map(|&j| set.iter().map(|&i| mu[i][j as usize]).fold(f32::NEG_INFINITY, f32::max)).collect();
                    let worst = ans.iter().copied().fold(f32::INFINITY, f32::min);
                    let mean = ans.iter().sum::<f32>() / ans.len() as f32;
                    let key = (worst, mean);
                    if best.map_or(true, |(k, _)| key > k) {
                        best = Some((key, [x as u8, y as u8, z as u8]));
                    }
                }
            }
        }
        let (_, mut set) = best.expect("three of at least three");
        let lead_key = |i: u8| {
            let r: Vec<f32> = opp.iter().map(|&j| mu[i as usize][j as usize]).collect();
            (r.iter().copied().fold(f32::INFINITY, f32::min), r.iter().sum::<f32>())
        };
        let mut li = 0;
        for k in 1..3 {
            if lead_key(set[k]) > lead_key(set[li]) {
                li = k;
            }
        }
        set.swap(0, li);
        lead_first(b, &mut set, &self.cfg.lead);
        set
    }

    /// Our options at team preview with a scorer: every three `onemega` allows (every three without
    /// it), ascending, each with each of its members as lead (only the first `lead` species among
    /// it when one is), the lead first and the other two ascending; the option that is `first`
    /// (today's preview: its three and lead) moved to the front, so an exact tie goes to it.
    fn preview_options(&self, b: &Battle, first: [u8; 3]) -> Vec<[u8; 3]> {
        let n = (b.n_own as usize).clamp(1, 6);
        let stones: Vec<bool> = (0..n).map(|i| holds_stone(b, i)).collect();
        let holders = stones.iter().filter(|x| **x).count();
        let one_mega = self.cfg.onemega && holders >= 1 && n - holders >= 2;
        let mut out: Vec<[u8; 3]> = Vec::new();
        for x in 0..n as u8 {
            for y in x + 1..n as u8 {
                for z in y + 1..n as u8 {
                    let set = [x, y, z];
                    if one_mega && set.iter().filter(|&&i| stones[i as usize]).count() != 1 {
                        continue;
                    }
                    let forced = self.cfg.lead.iter().find_map(|sp| set.iter().copied().find(|&i| b.sets[i as usize].species == *sp));
                    for &l in &set {
                        if forced.map_or(false, |f| f != l) {
                            continue;
                        }
                        let rest: Vec<u8> = set.iter().copied().filter(|&i| i != l).collect();
                        out.push([l, rest[0], rest[1]]);
                    }
                }
            }
        }
        if let Some(k) = out.iter().position(|o| same_option(o, &first)) {
            let o = out.remove(k);
            out.insert(0, o);
        }
        out
    }

    /// Their worlds at team preview: each possible three (`worlds::completions`, weighted by the
    /// bring rates) with builds as the turn search draws them (`worlds` 2 or more:
    /// `worlds::worlds`, max(`worlds`, threes) worlds, weighted by `theirmega` per draw; `worlds`
    /// 1: the fill's builds, `single_world`'s rule, per three, not weighted), each with each of its
    /// members as lead at a third of its weight; heaviest first (ties in that order); then the team
    /// preview rules cut those entries (`preview_rules`). (world, lead, weight), and what the rules
    /// removed.
    fn preview_worlds(&mut self, b: &Battle) -> (Vec<(World, u8, f64)>, PreviewCut) {
        let table = self.table_for(b);
        let ws: Vec<World> = if self.cfg.worlds >= 2 {
            let key = mix(b.key, self.cfg.seed);
            let n = self.cfg.previewdraws.max(1) as usize;
            let mut ws = opponent_worlds_with(b, self.cfg.fill, &table, self.cfg.worlds as usize, self.rates.as_deref(), key, self.cfg.checks);
            // `previewdraws` N: N independent draws of the same worlds (draw 0 is the one above, so
            // N = 1 is unchanged), each at 1/N of its weight; a later draw's worlds are numbered
            // after the earlier ones of the same three, so world ids stay distinct
            if n > 1 {
                let mut next: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
                for w in &ws {
                    let e = next.entry(w.three.clone()).or_insert(0);
                    *e = (*e).max(w.draw + 1);
                }
                for d in 1..n {
                    let more = opponent_worlds_with(b, self.cfg.fill, &table, self.cfg.worlds as usize, self.rates.as_deref(), mix(key, 0x9d00 + d as u64), self.cfg.checks);
                    for mut w in more {
                        let e = next.entry(w.three.clone()).or_insert(0);
                        w.draw = *e;
                        *e += 1;
                        ws.push(w);
                    }
                }
                for w in &mut ws {
                    w.weight /= n as f64;
                }
            }
            if ws.iter().any(|w| w.theirmega.is_some()) {
                self.fired.hit(R_THEIRMEGA);
            }
            ws
        } else {
            crate::worlds::completions(b, None)
                .iter()
                .enumerate()
                .map(|(ci, c)| {
                    let guesses = c.slots.iter().map(|&s| base_guess(b, s, self.cfg.fill)).collect();
                    let mut w = fill_world(b, self.cfg.fill, &table, self.cfg.checks, guesses, [false; TEAM]);
                    w.completion = ci;
                    w.weight = c.weight;
                    w
                })
                .collect()
        };
        let mut out: Vec<(World, u8, f64)> = Vec::with_capacity(3 * ws.len());
        for w in ws {
            let k = w.members.len().max(1) as f64;
            for m in &w.members {
                out.push((w.clone(), m.slot, w.weight / k));
            }
        }
        // `leads`: a world's builds are drawn before its lead is chosen, so the factor on the
        // lead's item acts on the entry's weight, over its mean across the lead's builds (a lead's
        // own odds do not move), the weights then summing as before
        if let Some(l) = self.leads.as_deref() {
            let before: f64 = out.iter().map(|e| e.2).sum();
            for (w, lead, x) in out.iter_mut() {
                let mon = &b.sides[1].team[*lead as usize % 6];
                let Some(m) = w.members.iter().find(|m| m.slot == *lead) else { continue };
                if let (Some(sp), Some(it), false) = (mon.species.or(mon.preview), m.guess.item, m.build == crate::complete::BuildKind::Given) {
                    *x *= l.relative(sp, table.get(sp), it);
                }
            }
            let after: f64 = out.iter().map(|e| e.2).sum();
            if after > 0.0 {
                out.iter_mut().for_each(|e| e.2 *= before / after);
            }
        }
        out.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        let cut = preview_rules(b, &mut out, &self.cfg.theirlead, self.cfg.previewmega);
        if cut.theirlead.as_ref().map_or(false, |x| x.1 > 0) {
            self.fired.hit(R_THEIRLEAD);
        }
        if cut.previewmega.map_or(false, |n| n > 0) {
            self.fired.hit(R_PREVIEWMEGA);
        }
        (out, cut)
    }

    /// Team preview with the scorer (header, "Team preview"): one position per (our option, their
    /// world), our Battle at our first turn request (`scorer::turn_one`), in one call; an option's
    /// score `blend` x its values weighted by the worlds' weights + (1 - `blend`) x its worst
    /// value; the best wins, an exact tie to the first option (`preview_options`). `first`: today's
    /// preview. The picks and the notes, with what the playouts start from (`PreviewOne`).
    fn scored_preview(&mut self, b: &Battle, sc: &mut dyn Scorer, first: [u8; 3]) -> Result<PreviewOne, String> {
        use crate::scorer::{blended, observe_request, turn_one, world_team, Batch, Position, N_OPP};
        let t0 = Instant::now();
        if (b.n_own as usize) < TEAM {
            return Err("fewer than three of ours".into());
        }
        let options = self.preview_options(b, first);
        let (worlds, cut) = self.preview_worlds(b);
        for (w, _, _) in &worlds {
            for _ in 0..world_problems(b, w).len() {
                self.fired.hit(R_INCOMPLETE);
            }
        }
        if options.is_empty() || worlds.is_empty() {
            return Err(format!("{} options, {} worlds", options.len(), worlds.len()));
        }
        let key = mix(mix(b.key, self.cfg.seed), 0x7072_6576);
        let mut obs = crate::observe::ObsArrays::new(options.len() * worlds.len().min(8));
        let mut pos: Vec<Position> = Vec::with_capacity(options.len() * worlds.len());
        // per world used, per option: the position's batch index (None: not built)
        let mut at: Vec<Vec<Option<usize>>> = Vec::with_capacity(worlds.len());
        let mut ids: Vec<String> = Vec::with_capacity(worlds.len());
        let (mut left_out, mut budget_stopped) = (0usize, false);
        let budget = self.cfg.previewms;
        for (k, (w, lead, _)) in worlds.iter().enumerate() {
            if budget > 0 && k > 0 && t0.elapsed().as_secs_f64() * 1000.0 > budget as f64 {
                budget_stopped = true;
                break;
            }
            ids.push(preview_world_id(w, *lead));
            let mut col = vec![None; options.len()];
            // their three as the State holds it: the lead first, then the others ascending
            let mut g = w.guesses();
            if let Some(p) = g.iter().position(|x| x.slot == *lead) {
                let x = g.remove(p);
                g.insert(0, x);
            }
            match world_team(b, &g) {
                Ok((team, picks)) => {
                    let seed = mix(key, k as u64);
                    for (o, opt) in options.iter().enumerate() {
                        match turn_one(b, *opt, &team, picks, seed) {
                            Ok((tb, _)) => {
                                let i = pos.len();
                                observe_request(&tb, ReqKind::Turn, &team, picks, &mut obs, i);
                                pos.push(Position { world: k as u16, root: true, root_index: i as u32, ours: o as i16, theirs: -1, our_action: -1, their_action: -1, history: false, after: 0, between: false, prev: -1, level: 0, parent: -1 });
                                col[o] = Some(i);
                            }
                            Err(_) => left_out += 1,
                        }
                    }
                }
                Err(_) => left_out += options.len(),
            }
            at.push(col);
        }
        let used = at.len();
        if pos.is_empty() {
            return Err("no preview position could be built".into());
        }
        let m = pos.len();
        crate::scorer::truncate(&mut obs, m);
        let obs_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let batch = Batch { battle_key: b.key, turn: b.turn, worlds: ids, positions: pos, obs, call: 1, offset: 0, preview: true };
        let (mut values, mut odds, mut ours) = (vec![0f32; m], vec![0f32; m * N_OPP], vec![0f32; m * N_OPP]);
        let t1 = Instant::now();
        self.scorer_counts.hit(S_PREVIEWS);
        let c = &mut self.scorer_counts.n;
        c[S_PREVIEW_POSITIONS] += m as u64;
        c[S_PREVIEW_OBS_US] += (obs_ms * 1000.0) as u64;
        c[S_PREVIEW_BUDGET] += budget_stopped as u64;
        if let Err(e) = sc.score_with_ours(&batch, &mut values, &mut odds, &mut ours) {
            if !sc.interrupted() {
                self.scorer_counts.hit(S_PREVIEW_ERRORS);
            }
            return Err(format!("scorer: {}", e));
        }
        drop(batch);
        let scorer_notes = sc.notes();
        let scorer_ms = t1.elapsed().as_secs_f64() * 1000.0;
        self.scorer_counts.n[S_PREVIEW_US] += (scorer_ms * 1000.0) as u64;
        let blend = self.cfg.blend;
        let weights: Vec<f64> = worlds[..used].iter().map(|x| x.2).collect();
        let value = |i: Option<usize>| i.map(|i| values[i] as f64).filter(|v| v.is_finite()).unwrap_or(f64::NAN);
        let matrix: Vec<Vec<f64>> = (0..options.len()).map(|o| at.iter().map(|col| value(col[o])).collect()).collect();
        let scores: Vec<Option<f64>> = matrix.iter().map(|row| blended(row, &weights, blend)).collect();
        let chosen = best_of(&scores).ok_or("no option was scored (every value left out)")?;
        let picks = if same_option(&options[chosen], &first) { first } else { options[chosen] };
        // the notes
        let num = |x: f64| if x.is_finite() { Json::from(x) } else { Json::Null };
        let ints = |v: &[u8]| Json::from(v.iter().map(|&k| Json::from(k as i64)).collect::<Vec<_>>());
        let mut o = Json::obj();
        o.set("preview", true);
        o.set("world_count", used as i64);
        let opts: Vec<Json> = options
            .iter()
            .zip(&matrix)
            .zip(&scores)
            .map(|((op, row), s)| {
                let mut x = Json::obj();
                x.set("picks", ints(op));
                x.set("mons", op.iter().map(|&i| Json::from(b.sets[i as usize].species.id())).collect::<Vec<_>>());
                x.set("score", num(s.unwrap_or(f64::NAN)));
                x.set("mean", num(blended(row, &weights, 1.0).unwrap_or(f64::NAN)));
                x.set("worst", num(blended(row, &weights, 0.0).unwrap_or(f64::NAN)));
                x
            })
            .collect();
        o.set("options", opts);
        o.set("chosen", chosen as i64);
        o.set("picks", ints(&picks));
        let opp = &b.sides[1];
        let mega_notes = self.cfg.checks.theirmega < 1.0 && self.cfg.worlds >= 2;
        let ws: Vec<Json> = worlds
            .iter()
            .enumerate()
            .map(|(k, (w, lead, weight))| {
                let mut x = Json::obj();
                x.set("id", preview_world_id(w, *lead));
                x.set("weight", *weight);
                x.set("used", k < used);
                let l = &opp.team[*lead as usize % 6];
                x.set("lead", l.species.or(l.preview).map_or(Json::Null, |s| Json::from(s.id())));
                let mut ms: Vec<&Member> = w.members.iter().collect();
                if let Some(p) = ms.iter().position(|m| m.slot == *lead) {
                    let m = ms.remove(p);
                    ms.insert(0, m);
                }
                x.set("three", ms.into_iter().map(|m| member_json(opp, m)).collect::<Vec<_>>());
                if mega_notes {
                    x.set("holders", w.holders as i64);
                    x.set("theirmega", w.theirmega.map_or(Json::Null, Json::from));
                }
                x
            })
            .collect();
        o.set("worlds", ws);
        // the team preview rules on their worlds, when on: what each removed (null: it did not act)
        if !self.cfg.theirlead.is_empty() {
            o.set(
                "theirlead",
                cut.theirlead.as_ref().filter(|x| x.1 > 0).map_or(Json::Null, |(sp, n)| {
                    let mut x = Json::obj();
                    x.set("leads", sp.iter().map(|s| Json::from(s.id())).collect::<Vec<_>>());
                    x.set("removed", *n as i64);
                    x
                }),
            );
        }
        if self.cfg.previewmega {
            o.set("previewmega", cut.previewmega.filter(|&n| n > 0).map_or(Json::Null, |n| Json::from(n as i64)));
        }
        o.set("matrix", matrix.iter().map(|row| Json::from(row.iter().map(|&v| num(v)).collect::<Vec<_>>())).collect::<Vec<_>>());
        o.set("answered_by", "scorer");
        o.set("reason", Json::Null);
        let mut x = Json::obj();
        x.set("scale", vec![Json::from(sc.scale().0), Json::from(sc.scale().1)]);
        x.set("blend", blend);
        x.set("positions", m as i64);
        x.set("left_out", left_out as i64);
        x.set("worlds_used", used as i64);
        x.set("worlds_available", worlds.len() as i64);
        x.set("previewms", budget as i64);
        x.set("previewdraws", if self.cfg.worlds >= 2 { self.cfg.previewdraws.max(1) as i64 } else { 1 });
        x.set("budget_stopped", budget_stopped);
        x.set("obs_ms", (obs_ms * 100.0).round() / 100.0);
        x.set("scorer_ms", (scorer_ms * 100.0).round() / 100.0);
        if let Some(j) = scorer_notes.as_deref().and_then(|t| Json::parse(t).ok()) {
            x.set("notes", j);
        }
        o.set("scorer", x);
        Ok(PreviewOne { picks, notes: o, options, worlds, scores, chosen, first, positions: m, obs_ms, scorer_ms })
    }
}

/// What the team preview rules removed from their (world, lead) entries (`preview_rules`):
/// `theirlead`, the listed species among their six (in the option's order) and the entries removed
/// (None: none listed is there, or the option is off); `previewmega`, the entries removed (None:
/// off). A rule that would have removed every entry (or every entry of weight above 0) removed
/// none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewCut {
    /// `theirlead`: the listed species present and the entries removed
    pub theirlead: Option<(Vec<SpeciesId>, usize)>,
    /// `previewmega`: the entries removed
    pub previewmega: Option<usize>,
}

/// The team preview rules on their (world, lead, weight) entries `es` of Battle `b`, in order
/// (header, "Team preview"): `theirlead` (`lead`, species ids; empty: off): when one of their six
/// (its preview species, or its species) is listed, only the entries whose lead is a listed species
/// present are kept; then `previewmega` (`mega`): the entries whose three holds no Mega Stone
/// holder (`World::holders`, `worlds::stone_holder`) are left out. A rule that would leave no
/// entry, or only entries of weight 0, changes nothing. The entries kept keep their order and
/// weights.
pub fn preview_rules(b: &Battle, es: &mut Vec<(World, u8, f64)>, lead: &[SpeciesId], mega: bool) -> PreviewCut {
    let mut cut = PreviewCut::default();
    let opp = &b.sides[1];
    let shown = |i: usize, s: SpeciesId| opp.team[i].preview == Some(s) || opp.team[i].species == Some(s);
    let present: Vec<SpeciesId> = lead.iter().copied().filter(|&s| (0..opp.team.len()).any(|i| shown(i, s))).collect();
    if !present.is_empty() {
        let leads = |l: u8| present.iter().any(|&s| shown(l as usize % 6, s));
        let removed = keep_entries(es, |e| leads(e.1));
        cut.theirlead = Some((present, removed));
    }
    if mega {
        cut.previewmega = Some(keep_entries(es, |e| e.0.holders > 0));
    }
    cut
}

/// `preview_rules`' cut: keeps the entries of `es` that pass `keep`, and returns how many it
/// removed; it removes none when it would keep no entry, or (their weights summing above 0) only
/// entries of weight 0, so the weighted mean and the playouts' draw always have weight to work
/// with.
fn keep_entries(es: &mut Vec<(World, u8, f64)>, keep: impl Fn(&(World, u8, f64)) -> bool) -> usize {
    let (mut kept, mut kept_w, mut all_w) = (0usize, 0.0f64, 0.0f64);
    for e in es.iter() {
        let w = if e.2.is_finite() { e.2.max(0.0) } else { 0.0 };
        all_w += w;
        if keep(e) {
            kept += 1;
            kept_w += w;
        }
    }
    if kept == 0 || kept == es.len() || (all_w > 0.0 && kept_w <= 0.0) {
        return 0;
    }
    let n = es.len() - kept;
    es.retain(|e| keep(e));
    n
}

/// Section 2.2's preview (`scored_preview`): its picks and notes, and what the playouts
/// (`playouts.rs`) start from: our options, every world available (world, lead, weight), each
/// option's score, the option chosen, the matchup preview's picks, and its positions and times.
struct PreviewOne {
    picks: [u8; 3],
    notes: Json,
    options: Vec<[u8; 3]>,
    worlds: Vec<(World, u8, f64)>,
    scores: Vec<Option<f64>>,
    chosen: usize,
    first: [u8; 3],
    positions: usize,
    obs_ms: f64,
    scorer_ms: f64,
}

/// The same option at preview: the same lead and the same three.
fn same_option(a: &[u8; 3], b: &[u8; 3]) -> bool {
    let mut x = *a;
    let mut y = *b;
    x[1..].sort();
    y[1..].sort();
    x == y
}

/// A preview world's id: its world's id (`World::id`) and `-l` with its lead's preview index.
fn preview_world_id(w: &World, lead: u8) -> String {
    format!("{}-l{}", w.id(), lead)
}

/// Our team member `i` holds a Mega Stone of its own species.
fn holds_stone(b: &Battle, i: usize) -> bool {
    let s = &b.sets[i];
    s.item.map_or(false, |it| it.data().mega_stone.iter().any(|(from, _)| *from == s.species))
}

/// Picks made with exactly one Mega Stone holder: a missing one replaces the last pick, extra ones
/// (after the first) give way to the lowest-index members without a stone not picked.
fn one_stone(set: &mut [u8; 3], stones: &[bool]) {
    let held: Vec<usize> = (0..3).filter(|&k| stones[set[k] as usize]).collect();
    let free = |set: &[u8; 3], want: bool| (0..stones.len()).find(|&i| stones[i] == want && !set.contains(&(i as u8))).map(|i| i as u8);
    if held.is_empty() {
        if let Some(i) = free(set, true) {
            set[2] = i;
        }
    }
    for &k in held.iter().skip(1) {
        if let Some(i) = free(set, false) {
            set[k] = i;
        }
    }
}

/// The first of `lead` (species as brought) among the three leads.
fn lead_first(b: &Battle, set: &mut [u8; 3], lead: &[SpeciesId]) {
    if let Some(k) = lead.iter().find_map(|sp| set.iter().position(|&i| b.sets[i as usize].species == *sp)) {
        set.swap(0, k);
    }
}

impl Player for LookaheadPlayer {
    fn name(&self) -> &'static str {
        "lookahead"
    }
    fn teampreview(&mut self, b: &Battle, _rng: &mut Rng) -> [u8; 3] {
        self.fired.hit(R_PREVIEW);
        // a new game: no notes of the last one, and none of its requests under this battle's key
        self.last = None;
        self.answered = None;
        self.preview_notes = None;
        self.requests.retain(|k, _| k.0 != b.key);
        let first = self.preview(b);
        if !self.cfg.previewscorer {
            return first;
        }
        let Some(mut sc) = self.scorer.take() else { return first };
        let t0 = Instant::now();
        // the scorer is put back whatever happens inside, a panic included
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.scored_preview(b, sc.as_mut(), first)));
        // with `previewplayouts`, the playouts from section 2.2's preview (contracts/SCORER.md
        // section 2.3); a failure there answers with section 2.2's pick (the third part: why)
        let r = match r {
            Ok(Ok(one)) if self.cfg.previewplayouts => {
                let (picks, notes) = (one.picks, one.notes.clone());
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.preview_playouts(b, sc.as_mut(), one, t0))) {
                    Ok(x) => Ok(Ok(x)),
                    Err(p) => {
                        self.scorer_counts.hit(S_PREVIEW_ERRORS);
                        Ok(Ok((picks, notes, Some(format!("panic in the preview playouts: {}", panic_text(&p))))))
                    }
                }
            }
            Ok(Ok(one)) => Ok(Ok((one.picks, one.notes, None))),
            Ok(Err(e)) => Ok(Err(e)),
            Err(p) => Err(p),
        };
        let stopped = sc.interrupted();
        self.scorer = Some(sc);
        let why = match r {
            Ok(Ok((picks, mut notes, failed))) => {
                notes.set("ms", (t0.elapsed().as_secs_f64() * 100_000.0).round() / 100.0);
                match failed {
                    None => self.answered = Some(("scorer", None)),
                    Some(e) => {
                        // section 2.2's pick answers; counted as a preview fallback
                        if !stopped {
                            self.fired.hit(R_PREVIEW_FALLBACK);
                        }
                        let why = format!("preview: playouts: {}", e);
                        notes.set("answered_by", "fallback");
                        notes.set("reason", short(&why));
                        self.answered = Some(("fallback", Some(why)));
                    }
                }
                self.preview_notes = Some(notes);
                return picks;
            }
            Ok(Err(e)) => e,
            Err(p) => {
                self.scorer_counts.hit(S_PREVIEW_ERRORS);
                format!("panic in the preview with the scorer: {}", panic_text(&p))
            }
        };
        // a scorer stopped by the caller: the answer is not used
        if !stopped {
            self.fired.hit(R_PREVIEW_FALLBACK);
        }
        self.answered = Some(("fallback", Some(format!("preview: {}", why))));
        first
    }
    fn choose_move(&mut self, b: &Battle, kind: ReqKind, rng: &mut Rng) -> usize {
        self.fired.hit(R_DECISIONS);
        self.last = None;
        self.answered = None;
        self.preview_notes = None;
        if self.scorer.is_some() {
            self.record(b, kind);
        }
        let l = legal(b, kind);
        if l.count() == 0 {
            self.answered = Some(("none", Some("no legal action".into())));
            return 0;
        }
        if let Some(a) = single(&l) {
            self.fired.hit(R_SINGLE);
            self.answered = Some(("single", None));
            return a;
        }
        let seed = mix(rng.next_u64(), self.cfg.seed);
        let t0 = Instant::now();
        let found = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.search(b, kind, seed))) {
            Ok(x) => x,
            Err(p) => {
                self.answered = Some(("fallback", Some(format!("panic: {}", panic_text(&p)))));
                None
            }
        };
        let a = match found {
            Some(a) if l.mask[a] => {
                self.answered = Some(("scorer", None));
                a
            }
            other => {
                if other.is_some() {
                    self.answered = Some(("fallback", Some("the search's action is not legal".into())));
                }
                // a scorer stopped by the caller: the answer is not used
                if !self.scorer.as_ref().map_or(false, |s| s.interrupted()) {
                    self.fired.hit(R_FALLBACK);
                }
                self.fallback.choose_move(b, kind, rng)
            }
        };
        let a = self.rule_guard(b, kind, &l, a);
        if let Some(last) = self.last.as_mut() {
            last.ms = t0.elapsed().as_secs_f64() * 1000.0;
            last.chosen = a;
        }
        a
    }
    fn fired(&self) -> Vec<(&'static str, u64)> {
        let scored = if self.scorer.is_some() { self.scorer_counts.list() } else { Vec::new() };
        self.fired.list().into_iter().chain(self.mask_fired.list()).chain(scored).collect()
    }
    fn search_notes(&mut self) -> Option<Json> {
        self.notes_json()
    }
    fn use_pool(&mut self, teams: &[[MonSpec; 6]]) {
        self.use_pool_dated(teams, &vec![None; teams.len()]);
    }
    fn use_pool_dated(&mut self, teams: &[[MonSpec; 6]], dates: &[Option<String>]) {
        // the pool's table, unless a builds file was given
        if self.cfg.builds.is_none() && !teams.is_empty() {
            self.table = Some(crate::sets::builds_for_dated(teams, dates, &self.cfg.filter));
            if self.weighs() {
                self.weigh_pool = Some(crate::sets::pool_copy(teams, dates, None));
                self.weighed = None;
            }
        }
    }
    fn use_pool_sets(&mut self, teams: &[[MonSpec; 6]], dates: &[Option<String>], sets: &[players::TeamSets]) {
        // the pool's table with its alternatives and live sightings (`seenweight`), unless a builds
        // file was given
        if self.cfg.builds.is_none() && !teams.is_empty() {
            self.table = Some(crate::sets::builds_for_pool(teams, dates, sets, &self.cfg.filter, self.cfg.seenweight));
            if self.weighs() {
                self.weigh_pool = Some(crate::sets::pool_copy(teams, dates, Some(sets)));
                self.weighed = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use battle::ItemState;

    /// equal at the examples' one decimal (two for share 1)
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn a_reason_is_at_most_200_characters() {
        assert_eq!(short(&"é".repeat(200)), "é".repeat(200));
        let s = short(&"é".repeat(201));
        assert_eq!(s.chars().count(), 200);
        assert!(s.ends_with("..."));
    }

    #[test]
    fn a_pokemon_is_worth_its_hp_and_standing() {
        for (h, quarter, flat) in [(1.0, 11.0, 11.0), (0.5, 8.3, 10.5), (0.25, 6.5, 10.25), (0.05, 4.2, 10.05)] {
            assert!(close(mon_value(h, 0.25), quarter), "{} share 0.25: {}", h, mon_value(h, 0.25));
            assert!(close(mon_value(h, 1.0), flat), "{} share 1: {}", h, mon_value(h, 1.0));
        }
        assert!((mon_value(0.05, 0.25) - (0.05 + 2.5 + 7.5 * 0.05f64.sqrt())).abs() < 1e-12);
        assert_eq!(mon_value(0.0, 0.25), 0.0);
        // share 0: the standing value is all in sqrt(HP)
        assert!(close(mon_value(0.25, 0.0), 0.25 + 5.0));
    }

    #[test]
    fn gains_are_discounted_and_losses_are_not() {
        assert_eq!(counted(4.0, 1, 0.5), 4.0);
        assert_eq!(counted(4.0, 3, 0.5), 1.0);
        assert_eq!(counted(-4.0, 3, 0.5), -4.0);
        // discount 1: the sum of a line's rewards is its last position less its first
        let p = [3.0, 7.5, -2.0, 1.25, 30.0];
        let sum: f64 = p.windows(2).enumerate().map(|(t, w)| counted(w[1] - w[0], t as u32 + 1, 1.0)).sum();
        assert!((sum - (p[4] - p[0])).abs() < 1e-12);
        // below 1, only the gains shrink
        let d: f64 = p.windows(2).enumerate().map(|(t, w)| counted(w[1] - w[0], t as u32 + 1, 0.8)).sum();
        let want = 4.5 - 9.5 + 3.25 * 0.64 + 28.75 * 0.512;
        assert!((d - want).abs() < 1e-12, "{} {}", d, want);
    }

    fn mon(sp: &str) -> MonState {
        let s = SpeciesId::from_id(sp).unwrap();
        MonState { species: Some(s), preview: Some(s), ..MonState::default() }
    }

    fn spec(sp: &str, item: &str, ability: &str, mv: &[&str]) -> MonSpec {
        let mut moves = [MoveId::NONE; 4];
        for (i, m) in mv.iter().enumerate() {
            moves[i] = MoveId::from_id(m).unwrap();
        }
        MonSpec { species: SpeciesId::from_id(sp).unwrap(), item: ItemId::from_id(item).unwrap_or(ItemId::NONE), ability: AbilityId::from_id(ability).unwrap(), moves, nmoves: mv.len() as u8, nature: 0, evs: [0; 6], gender: 1 }
    }

    #[test]
    fn a_build_must_agree_with_the_reveals() {
        let c = spec("garchomp", "choicescarf", "roughskin", &["earthquake", "dragonclaw", "stoneedge", "firefang"]);
        assert!(agrees(&mon("garchomp"), &c, false));
        let mut m = mon("garchomp");
        m.moves[0] = Some(MoveId::from_id("earthquake").unwrap());
        assert!(agrees(&m, &c, false));
        m.moves[1] = Some(MoveId::from_id("swordsdance").unwrap());
        assert!(!agrees(&m, &c, false), "a move it did not have");
        let m = MonState { item: ItemState::Held(ItemId::from_id("leftovers").unwrap()), ..mon("garchomp") };
        assert!(!agrees(&m, &c, false), "another item shown");
        assert!(agrees(&m, &c, true), "items may have changed hands");
        let m = MonState { item: ItemState::Gone(Some(ItemId::from_id("choicescarf").unwrap())), ..mon("garchomp") };
        assert!(agrees(&m, &c, false), "the item it lost");
        let m = MonState { ability: Some(AbilityId::from_id("sandveil").unwrap()), ..mon("garchomp") };
        assert!(!agrees(&m, &c, false), "another ability shown");
        // a Mega held its stone
        let mega = MonState { form: SpeciesId::from_id("garchompmega"), mega: true, ..mon("garchomp") };
        assert!(!agrees(&mega, &c, false));
        let st = spec("garchomp", "garchompite", "roughskin", &["earthquake", "dragonclaw", "stoneedge", "firefang"]);
        assert!(agrees(&mega, &st, false));
    }
}
