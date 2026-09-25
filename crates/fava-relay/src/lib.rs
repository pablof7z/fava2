//! One Nostr relay: its connection while something needs it, and the NIP-01
//! verbs on it — REQ, COUNT, EVENT, NOTICE — plus NIP-42 AUTH and the
//! relay's NIP-11 document.
//!
//! A [`Relay`] is a stable, non-demanding identity. Explicit connection and
//! operation handles demand its WebSocket connection. Apps get relays from a
//! pool (`fava-relay-pools`), which keeps one per `(URL, required account)`.
#![doc = include_str!("../README.md")]

mod context;
mod relay;
mod transport;
mod wire;

#[cfg(test)]
mod tests;

pub use context::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, AuthenticationSigner, Decline, RelayDocument,
};
pub use relay::{Count, Notices, Relay, RelayConnection, Req, ReqPhase, ReqState, Sent};
pub use transport::{
    BoxFuture, DocumentResult, Transport, TransportError, TransportSession, TransportWriter,
    channel_transport,
};
pub use wire::{InboundFrame, OutboundFrame, WireError, decode, encode};
