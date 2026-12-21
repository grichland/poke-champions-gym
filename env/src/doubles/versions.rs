//! Guessed versions of the hidden side in doubles: `fours` (the weight of each four it may have
//! brought), `legal` (what a build may hold under a named ruleset), `fill` (a complete build when
//! the table has none that passes), `draw` (the versions: fours, weights and drawn builds) and
//! `slot` (a version as an ordinary per-seat game waiting on our seat's decision).

pub mod fours;
pub mod legal;
pub mod fill;
pub mod draw;
pub mod slot;
