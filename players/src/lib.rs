//! The scripted singles Players (PROJECT.md G5, D4, D7): random, max damage and tower, plus
//! best-matchup max damage, disciplined, endgame and the strategy pilots, which follow the reference
//! Python players' rules. Each reads a Battle only (what one side knows) and chooses inside
//! `battle::legal`. Each module's header lists its rules. The doubles players live in [`doubles`].
//!
//! Actions are the Battle's layout: 0..=3 moves, 4..=7 the same moves with Mega Evolution, 8..=10 switches
//! to `picks[0..=2]`. Team preview returns three indices into the own team, lead first.

pub mod best_matchup;
pub mod chain;
pub mod disciplined;
pub mod doubles;
pub mod endgame;
pub mod estimate;
pub mod fired;
pub mod gen;
pub mod lists;
pub mod matchup;
pub mod max_damage;
pub mod order;
pub mod pilots;
pub mod random;
pub mod rng;
pub mod threat;
pub mod tower;
pub mod usable;
pub mod view;

use battle::{Battle, ReqKind};
use cg_engine::sim::options::MonSpec;

pub use estimate::{estimate, Estimator, Hit, ROLL_MAX, ROLL_MID, ROLL_MIN};
pub use best_matchup::BestMatchupPlayer;
pub use disciplined::DisciplinedPlayer;
pub use endgame::EndgamePlayer;
pub use max_damage::MaxDamagePlayer;
pub use pilots::PilotPlayer;
pub use random::RandomPlayer;
pub use rng::Rng;
pub use tower::TowerPlayer;
pub use view::{Fighter, FieldView};

/// Something that chooses for one side from what that side knows.
pub trait Player: Send {
    /// The Player's registry name (one of [`NAMES`] for the built-in ones).
    fn name(&self) -> &'static str;
    /// Three indices into the own team (`battle_start.own_team`), lead first.
    fn teampreview(&mut self, b: &Battle, rng: &mut Rng) -> [u8; 3];
    /// An action index inside `battle::legal(b, kind)`. Returns 0 only when nothing is legal.
    fn choose_move(&mut self, b: &Battle, kind: ReqKind, rng: &mut Rng) -> usize;
    /// Rule names and how often each fired since the Player was made (empty for players without them).
    fn fired(&self) -> Vec<(&'static str, u64)> {
        Vec::new()
    }
    /// The team pool the run draws from, for players that read it (the style pilots' usage table). Others
    /// ignore it.
    fn use_pool(&mut self, _teams: &[[MonSpec; 6]]) {}
    /// `use_pool` with each team's date (ISO; None undated), for players that keep only recent teams
    /// (`lookahead@recent=N`). Default: `use_pool`.
    fn use_pool_dated(&mut self, teams: &[[MonSpec; 6]], _dates: &[Option<String>]) {
        self.use_pool(teams)
    }
    /// `use_pool_dated` with what each team holds beyond one set per member (`TeamSets`: build alternatives
    /// with shares, a live team's brings), for players that count builds (`lookahead`'s table). Default:
    /// `use_pool_dated`.
    fn use_pool_sets(&mut self, teams: &[[MonSpec; 6]], dates: &[Option<String>], _sets: &[TeamSets]) {
        self.use_pool_dated(teams, dates)
    }
    /// Reads the opponent's true sets where the caller has them (`choose_move_truth`). Default: no.
    fn wants_truth(&self) -> bool {
        false
    }
    /// `choose_move` given the opponent's true sets; what may be chosen still comes from `b`. Default:
    /// `choose_move`.
    fn choose_move_truth(&mut self, b: &Battle, _truth: &OppTruth, kind: ReqKind, rng: &mut Rng) -> usize {
        self.choose_move(b, kind, rng)
    }
    /// What the search behind the last `choose_move` saw, for a live reply's `notes.search`. Default:
    /// nothing (players without a search).
    fn search_notes(&mut self) -> Option<battle::json::Json> {
        None
    }
}

/// What one team of a pool holds beyond one set per member (docs/guide.md, "Weighted teams, build
/// alternatives and brings"): build alternatives, whether it was recorded on the ladder, its recorded
/// brings and its weight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamSets {
    /// Per member, its build alternatives with shares normalised to sum 1 (empty: the plain set of the
    /// pool's team).
    pub members: [Vec<(MonSpec, f64)>; 6],
    /// Whether the team was recorded on the ladder by the live-play client (`source` "pcsa-ladder").
    pub ladder: bool,
    /// Per member, in how many of the recorded battles (`brings`) it was brought.
    pub brought: [u32; 6],
    /// Battles recorded (`brings` entries).
    pub battles: u32,
    /// The team's `weight` (None: not given, read as 1): a build table counts its sets that many times.
    pub weight: Option<f64>,
    /// Per recorded battle (`brings`, in order): its day (days from 1970-01-01, from the team's
    /// `battles` list by battle id; None when not dated) and the members brought, one bit per slot.
    /// Read only by the table's per-battle weighting (`env::sets::Weigh`: `lookahead` options
    /// `teammates` and `decay`).
    pub sightings: Vec<(Option<i64>, u8)>,
    /// Per member, whether its `confirmed` parts name an item (a battle showed it). False for a member
    /// written as a plain set. Read only by the table's `guessweight` (`env::sets::Weigh::guess`).
    pub item_seen: [bool; 6],
}

impl TeamSets {
    /// Nothing beyond the plain sets: no alternatives, no recorded brings, no weight other than 1.
    pub fn is_plain(&self) -> bool {
        self.members.iter().all(|m| m.is_empty()) && self.battles == 0 && self.weight.map_or(true, |w| w == 1.0)
    }
}

/// The opponent's six sets as brought to preview (by preview slot) and which three it brought: the game's
/// truth, for training-only callers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OppTruth {
    /// The six sets, by preview slot.
    pub sets: [MonSpec; 6],
    /// Which preview slots were brought (three are true).
    pub brought: [bool; 6],
}

/// Rule options; each can be flipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Take the Mega variant of a move whenever Mega Evolution is offered.
    pub mega_when_offered: bool,
    /// Drop a status move the Battle shows cannot work.
    pub skip_status_that_cannot_work: bool,
    /// Drop a move whose volatile the target already has (confusion, attraction, Leech Seed, ...).
    pub skip_repeat_volatile: bool,
    /// With no revealed damaging move the foe cannot KO us, so setup counts as safe.
    pub setup_safe_without_revealed_attacks: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { mega_when_offered: true, skip_status_that_cannot_work: true, skip_repeat_volatile: true, setup_safe_without_revealed_attacks: true }
    }
}

/// Every built-in Player's name, in this order.
pub const NAMES: [&str; 10] = [
    "random",
    "max_damage",
    "tower",
    "best_matchup_max_damage",
    "disciplined",
    "endgame",
    "pilot_encore",
    "pilot_weather",
    "pilot_hazard",
    "pilot_priority",
];

/// Makes a fresh built-in Player by name (one of [`NAMES`]); None for an unknown name.
pub fn by_name(name: &str) -> Option<Box<dyn Player>> {
    use pilots::Kind;
    Some(match name {
        "random" => Box::new(RandomPlayer::default()),
        "max_damage" => Box::new(MaxDamagePlayer::default()),
        "tower" => Box::new(TowerPlayer::default()),
        "best_matchup_max_damage" => Box::new(BestMatchupPlayer::default()),
        "disciplined" => Box::new(DisciplinedPlayer::default()),
        "endgame" => Box::new(EndgamePlayer::default()),
        "pilot_encore" => Box::new(PilotPlayer::of(Kind::Encore)),
        "pilot_weather" => Box::new(PilotPlayer::of(Kind::Weather)),
        "pilot_hazard" => Box::new(PilotPlayer::of(Kind::Hazard)),
        "pilot_priority" => Box::new(PilotPlayer::of(Kind::Priority)),
        _ => return None,
    })
}

/// The lowest legal action in a range, if any.
pub(crate) fn first_legal(mask: &[bool; battle::N_ACTIONS], range: std::ops::Range<usize>) -> Option<usize> {
    range.into_iter().find(|&i| mask[i])
}
