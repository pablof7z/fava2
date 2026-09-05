//! Semantic demand versus wire state experiment.
//!
//! Three modules form a strict dependency chain:
//!
//! ```text
//! demand  ←  transport  ←  relays
//! ```
//!
//! `demand` contains zero wire vocabulary. `transport` defines the wire
//! identity types (`ConnectionId`, `ReqId`) and the fake transport.
//! `relays` is the sole owner of wire state and derives it from demand.

pub mod demand;
pub mod relays;
pub mod transport;
pub mod world;
