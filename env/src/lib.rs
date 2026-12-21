//! Champions Gym environment core.
//!
//! The crate turns the battle engine into a training environment and hosts the players that search
//! it:
//! - `enumerate`: every outcome of a step with its exact probability, or one sampled outcome.
//! - `game`: copyable games that carry their own outcome source.
//! - `views`: what each seat can see of a game.
//! - `batch`: the batched strict turn-taking environment, fed from a team pool (`teams`).
//! - `observe`, `masks`, `labels`: observation arrays, legal-action masks and action labels.
//! - `builtin`: the names of every built-in player, including the searching `lookahead` player.
//! - `doubles`: the doubles environment and the doubles live-play session.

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
