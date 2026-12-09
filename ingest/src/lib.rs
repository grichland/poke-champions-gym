//! The doubles ingestor: Showdown doubles logs read into engine rows and States, and engine games written
//! back as Showdown-style lines.
//!
//! - `line`: the typed protocol line, `parse` and printing;
//! - `hp`: the percent form of HP, the values a shown percent allows and the fill;
//! - `write`: an engine doubles game as lines (`Writer`);
//! - `follow`: the Follower, the public record, each step's rows and decisions with what the log shows of
//!   each choice; `follow::online`, the same reader fed as a game is shown, with requests opened on the way;
//! - `picks`: the picks read from the whole log, and the games refused;
//! - `reveal`: what the log shows of each brought build (`Shown`), the test that rules a build out by it
//!   (`excluded`, `items_free`) and its check on games whose true sheets are known (`reveal::check`);
//! - `build`: the State builder from the record at a decision, the sheets and the picks, with the table of
//!   rules for what a public log cannot show (`FILL_RULES`) and the observation columns each reaches;
//! - `guess`: the builder for a game whose one side is guessed (`build_sheets`), the record-level checks of a
//!   guess (`check_guess`) and its check on games whose true sheets are known (`guess::check`);
//! - `label`: what a position's label allows among its legal choices, and a seat's label over its legal pairs;
//! - `game`: a game of a clean set as steps built on demand, the seats asked at each and their labels;
//! - `turn`: the one-turn check: a step's known pairs played from its State against the next step;
//! - `diff`: every difference between two States, by field;
//! - `mirror`: a game relabelled into the frame of picks read from its log (slots renumbered, positions
//!   exchanged on a mirrored side);
//! - `gates`: the tape gates of `ingest_tapes` (feature `harness`, on by default: it brings in the rig and the
//!   players' doubles view).

pub mod build;
pub mod diff;
pub mod follow;
pub mod game;
#[cfg(feature = "harness")]
pub mod gates;
pub mod guess;
pub mod hp;
pub mod label;
pub mod line;
pub mod mirror;
pub mod picks;
pub mod reveal;
pub mod turn;
pub mod write;

pub use build::FILL_RULES;

/// The reader's version: raised whenever a rule of `FILL_RULES`, the reading of lines or the builder changes
/// what a set made from replays holds.
pub const VERSION: &str = "1";
