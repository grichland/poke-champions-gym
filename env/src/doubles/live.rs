//! The doubles live session (`contracts/LIVE-DOUBLES.md`): `spec` (what the contract holds,
//! `live_spec`), `message` (the controller's messages read with no session state), `reply` (the
//! shape of CG's replies), `board` (the reference board a request's mask comes from), `picker` (the
//! preview pickers) and `session` (the session itself). JSON is `battle::json`.

pub mod board;
pub mod message;
pub mod picker;
pub mod reply;
pub mod session;
pub mod spec;

pub use message::{parse, parse_text, Body, Code, Known, Message, MsgError, Order, Tables};
pub use reply::{check_reply, check_reply_text, ReplyKind};
pub use spec::{live_spec, LiveSpec, CONTRACT};
