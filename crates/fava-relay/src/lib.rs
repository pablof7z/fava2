//! One Nostr relay: its connection while something needs it, and the NIP-01
//! verbs on it — REQ, search, COUNT, EVENT, NOTICE — plus NIP-42 AUTH and the
//! relay's NIP-11 document.
//!
//! A [`Relay`] handle is the demand for the relay's connection. The
//! [`RelayContext`] holds what all relays share. Apps get relays from a pool
//! (`fava-relay-pools`), which keeps one per URL.

mod context;
mod relay;
mod transport;
mod wire;

#[cfg(test)]
mod tests;

pub use context::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, AuthenticationSigner, Decline, EventAcceptance, EventAcceptor,
    RelayContext, RelayDocument,
};
pub use relay::{Count, Notices, Relay, Req, ReqItem, Sent, WeakRelay};
pub use transport::{
    BoxFuture, DocumentResult, Transport, TransportError, TransportSession, TransportWriter,
    channel_transport,
};
pub use wire::{InboundFrame, OutboundFrame, WireError, decode, encode};
