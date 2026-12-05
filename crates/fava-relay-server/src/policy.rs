//! Caller-supplied relay policy hooks and per-connection context.

use std::collections::BTreeSet;
use std::net::SocketAddr;

use fava_primitives::{Event, FilterSnapshot, PublicKey};

/// Unique identifier for one active WebSocket connection on a [`crate::RelayServer`].
pub type ConnectionId = u64;

/// Snapshot of a peer connection passed to [`RelayPolicy`] hooks.
#[derive(Debug, Clone)]
pub struct ConnectionContext {
    /// Server-assigned connection identifier.
    pub id: ConnectionId,
    /// Remote TCP socket address of the connected peer.
    pub peer_addr: SocketAddr,
    /// NIP-42 challenge issued to this connection, if [`crate::AuthConfig`] is enabled.
    pub challenge: Option<String>,
    /// Public keys that have successfully completed NIP-42 `AUTH` on this connection.
    pub authenticated_pubkeys: BTreeSet<PublicKey>,
}

/// Write-admission decision returned by [`RelayPolicy::on_write`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteDecision {
    /// Admit the event through Nostr lifecycle rules, storage, and live fan-out.
    Accept,
    /// Reject the event and reply with `OK false` carrying this machine-readable NIP-01 reason
    /// (for example `"blocked: ..."`, `"auth-required: ..."`, or `"restricted: ..."`).
    Reject(String),
}

/// Subscription-request decision returned by [`RelayPolicy::on_req`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadDecision {
    /// Allow opening or replacing the subscription.
    Allow,
    /// Reject the `REQ` and reply with `CLOSED` carrying this reason
    /// (for example `"auth-required: ..."` or `"restricted: ..."`).
    Close(String),
}

/// Application policy hooks layered around `fava-relay-server`'s shared Nostr mechanics.
#[async_trait::async_trait]
pub trait RelayPolicy: Send + Sync + 'static {
    /// Called after cryptographic verification and kind-22242 exclusion, before storage and broadcast.
    async fn on_write(&self, _ctx: &ConnectionContext, _event: &Event) -> WriteDecision {
        WriteDecision::Accept
    }

    /// Called when a peer opens or replaces a `REQ` subscription, before backfill.
    async fn on_req(
        &self,
        _ctx: &ConnectionContext,
        _subscription_id: &str,
        _filters: &[FilterSnapshot],
    ) -> ReadDecision {
        ReadDecision::Allow
    }

    /// Called for each candidate event during historical backfill and live delivery.
    /// Returning `false` omits the event for this connection without leaking it.
    fn can_read_event(&self, _ctx: &ConnectionContext, _event: &Event) -> bool {
        true
    }
}

/// Default policy that accepts all verified events and allows all subscriptions and reads.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct AllowAllPolicy;

impl RelayPolicy for AllowAllPolicy {}
