//! Caller-supplied relay policy hooks and per-connection context.

use std::collections::BTreeSet;
use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;

use fava_event_model::DeletionTarget;
use fava_primitives::{Event, EventId, FilterSnapshot, PublicKey};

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

/// Side effects returned by [`RelayPolicy::on_stored`] after a non-ephemeral client event
/// passes the lifecycle gate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteEffects {
    /// Additional signed events emitted by the relay policy (for example relay-authored state
    /// snapshots). Each event is verified, admitted through Nostr lifecycle rules (bypassing
    /// [`RelayPolicy::on_write`]), and broadcast on admission.
    pub emit: Vec<Event>,
    /// Exact stored event IDs to hard-delete with the triggering event's cache changes.
    pub delete_ids: Vec<EventId>,
    /// Deletion tombstones resolved via `fava_event_store::resolve_deletions` and recorded in
    /// storage so deleted events cannot be re-submitted.
    pub mark_deleted: Vec<DeletionTarget>,
}

/// Summary of a stored event batch accepted into the cache, passed to [`StoredEffects::on_commit`].
#[derive(Debug)]
pub struct CommittedEffects<'a> {
    /// Client event that triggered this commit.
    pub trigger: &'a Arc<Event>,
    /// Whether `trigger` was accepted into the cache (`false` when cancelled by `delete_ids`,
    /// `mark_deleted`, or an intra-batch deletion in `emit`).
    pub trigger_committed: bool,
    /// Actually admitted emitted events from [`WriteEffects::emit`] (and stored if non-ephemeral).
    pub emitted: &'a [Arc<Event>],
    /// Event IDs deleted by this commit.
    pub delete_ids: &'a [EventId],
    /// Deletion tombstones recorded by this commit.
    pub mark_deleted: &'a [DeletionTarget],
}

pub(crate) type CommitHook = Box<dyn FnOnce(&CommittedEffects<'_>) + Send>;

/// Storage effects and optional synchronous post-commit hook returned by [`RelayPolicy::on_stored`].
#[derive(Default)]
pub struct StoredEffects {
    /// Pure storage mutations and events to emit.
    pub effects: WriteEffects,
    on_commit: Option<CommitHook>,
}

impl fmt::Debug for StoredEffects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredEffects")
            .field("effects", &self.effects)
            .field("has_on_commit", &self.on_commit.is_some())
            .finish()
    }
}

impl From<WriteEffects> for StoredEffects {
    fn from(effects: WriteEffects) -> Self {
        Self::new(effects)
    }
}

impl StoredEffects {
    /// Wraps pure [`WriteEffects`] without a post-commit hook.
    pub fn new(effects: WriteEffects) -> Self {
        Self {
            effects,
            on_commit: None,
        }
    }

    /// Attaches a synchronous hook invoked under the admission lock after the batch becomes
    /// visible in the cache and before live subscription broadcast. Physical writes run separately.
    #[must_use]
    pub fn on_commit(mut self, f: impl FnOnce(&CommittedEffects<'_>) + Send + 'static) -> Self {
        self.on_commit = Some(Box::new(f));
        self
    }

    pub(crate) fn into_parts(self) -> (WriteEffects, Option<CommitHook>) {
        (self.effects, self.on_commit)
    }
}

/// Application policy hooks layered around `fava-relay-server`'s shared Nostr mechanics.
#[async_trait::async_trait]
pub trait RelayPolicy: Send + Sync + 'static {
    /// Called after cryptographic verification and kind-22242 exclusion, before storage and broadcast.
    /// For stored (non-ephemeral) events, evaluated under `ServerState::admission` mutex.
    async fn on_write(&self, _ctx: &ConnectionContext, _event: &Event) -> WriteDecision {
        WriteDecision::Accept
    }

    /// Called under `ServerState::admission` mutex after a non-ephemeral client event passes the
    /// lifecycle gate, before committing the trigger event or broadcasting.
    /// Returning `Err(msg)` aborts commit and broadcast (dropping all `on_commit` hooks) and
    /// replies `OK false msg`.
    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        _event: &Event,
    ) -> Result<StoredEffects, String> {
        Ok(StoredEffects::default())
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

    /// Additional NIP numbers supported by this policy, merged (deduplicated and sorted) into
    /// `RelayInfo::supported_nips` when NIP-11 metadata is configured.
    fn supported_nips(&self) -> &[u16] {
        &[]
    }
}

pub(crate) fn can_read_event(
    policies: &[Arc<dyn RelayPolicy>],
    ctx: &ConnectionContext,
    event: &Event,
) -> bool {
    policies
        .iter()
        .all(|policy| policy.can_read_event(ctx, event))
}
