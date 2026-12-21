//! Engine side of the test rig: the resolver behind the contract's protocol (tools/rig/CONTRACT.md),
//! its snapshot, options and events.

/// Doubles tape replay: the engine against recorded doubles games.
pub mod doubles;
/// A minimal JSON value, parser and writer.
pub mod json;
/// The resolver as the rig drives it: battles, snapshots, options and events.
pub mod newsim;
/// The JSON-lines protocol, engine side.
pub mod protocol;
