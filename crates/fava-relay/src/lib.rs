//! Nostr relay wire messages.
#![doc = include_str!("../README.md")]

mod auth;
mod candidates;
mod cover;
mod parked;
mod pending_sends;
mod relay;
mod requests;
mod transport;
#[cfg(feature = "uniffi")]
pub mod uniffi;
mod wire;

pub use auth::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, Decline,
};
pub use relay::{
    Connection, Relay, RelayAccountMatch, RelayAuthState, RelayBuilder, RelayDocument,
    RelaySubscription, Req, ReqOptions, ReqProgress, ReqState, SendHandle, SendOutcome,
    SendProgress, SendReply,
};
pub use requests::DEFAULT_REQ_DEBOUNCE;
pub use transport::{
    BoxFuture, Traffic, TrafficCallback, Transport, TransportConnection, TransportError,
    TransportSession,
};
pub use wire::{ClientMessage, RelayMessage, WireError, decode, encode};

#[cfg(feature = "uniffi")]
pub use uniffi::AnyTransport;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();
