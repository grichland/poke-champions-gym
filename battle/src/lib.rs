//! The Battle: what one player knows of a battle, built only from the events of contracts/LIVE.md.
//!
//! The same builder runs in training, where the engine emits the events, and in live play, where a
//! controller reads them from the game, so a Player sees the same state in both. Besides the state and
//! its builder, the crate holds the event and message types with their JSON form, the legal action set,
//! the evidence facts about opposing builds (entries, items, damage, speed), the running counters of
//! the observation, and the live session protocol.

/// The builder that turns messages into a `Battle`.
pub mod builder;
/// The protocol's messages and events, with their JSON form.
pub mod event;
/// Evidence facts about opposing builds (entry announcements).
pub mod facts;
/// Damage facts: the HP one hit took, with its context.
pub mod facts_damage;
/// Item-effect evidence: rows an item would have written that did not come.
pub mod facts_items;
/// Item facts beyond the generated tables.
pub mod items;
/// A minimal JSON value, parser and writer.
pub mod json;
/// The legal action set of our side.
pub mod legal;
/// The live battle session.
pub mod live;
/// Turn order as evidence of speed.
pub mod speed;
/// The `Battle` state and its types.
pub mod state;
/// Running counters of a Battle.
pub mod track;

pub use builder::{Anomaly, Builder, Input};
pub use event::*;
pub use legal::{legal, order_for, Forced, Legal};
pub use state::*;
