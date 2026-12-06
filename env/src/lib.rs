//! CG environment core: every outcome of a step with its probability (`enumerate`), copyable games with
//! their outcome source (`game`), each seat's view of a game (`views`), and a batched strict turn-taking environment (`batch`) fed from a team
//! pool (`teams`). `builtin` names every built-in Player, the searching `lookahead` among them.

pub mod batch;
pub mod builtin;
pub mod coherence;
pub mod complete;
pub mod damage;
pub mod doubles;
pub mod enumerate;
pub mod from_battle;
pub mod game;
pub mod hidden;
pub mod labels;
pub mod lookahead;
pub mod masks;
pub mod observe;
pub mod opp_sets;
pub mod pool;
pub mod ruleset;
pub mod scorer;
pub mod sets;
pub mod speedfix;
pub mod style;
pub mod teams;
pub mod views;
pub mod worlds;

pub use batch::{BatchEnv, BattleRule, Counters, Rule, EnvConfig, Picker, GameResult, LegalRule, Pending, RequestKind, SlotSave, StateRule};
pub use enumerate::{enumerate_start, enumerate_step, enumerate_with, sample_step, EnumOptions, Enumeration, Outcome, Replay, Sampler};
pub use game::{tape_of, Game};
pub use labels::{Label, N_OPP_ACTIONS};
pub use observe::{ObsArrays, ObsBatch, ObsOptions, Oracle, N_ALL_ACTIONS, PREVIEW0};
pub use opp_sets::{OppSet, OppSets};
pub use teams::{TeamMode, TeamPool};
pub use views::{Source, Tracked, Views, KIND_NONE};
