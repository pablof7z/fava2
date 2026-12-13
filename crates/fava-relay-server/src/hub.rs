//! Live subscription registry and non-blocking fan-out over [`fava_primitives::FilterIndex`].

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use bytes::Bytes;
use fava_primitives::{Event, FilterIndex, FilterSnapshot, PreparedEvent, PublicKey, RelayMessage};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::policy::{ConnectionContext, ConnectionId, RelayPolicy};

/// Per-subscription monotonic slot separating replacements that reuse a client `sub_id`.
pub(crate) type SubscriptionSlot = u64;

/// Composite key indexed inside [`FilterIndex`].
pub(crate) type SubscriptionKey = (ConnectionId, SubscriptionSlot);

/// Default maximum live events staged while one subscription is backfilling history.
pub(crate) const DEFAULT_MAX_BACKFILL_STAGED: usize = 256;

/// Reason sent in `CLOSED` when a backfilling subscription exceeds `max_staged`.
pub(crate) const BACKFILL_STAGING_OVERFLOW_REASON: &str = "error: backfill staging limit exceeded";

/// Frame queued on a peer's bounded outbound channel.
#[derive(Debug, Clone)]
pub(crate) enum OutboundMessage {
    Relay(RelayMessage),
    Pong(Bytes),
}

struct RegisteredConnection {
    id: ConnectionId,
    peer_addr: SocketAddr,
    challenge: Option<String>,
    authenticated_pubkeys: Arc<RwLock<BTreeSet<PublicKey>>>,
    outbound: mpsc::Sender<OutboundMessage>,
    disconnect: CancellationToken,
}

impl RegisteredConnection {
    fn context(&self) -> ConnectionContext {
        ConnectionContext {
            id: self.id,
            peer_addr: self.peer_addr,
            challenge: self.challenge.clone(),
            authenticated_pubkeys: self
                .authenticated_pubkeys
                .read()
                .expect("authenticated_pubkeys lock poisoned")
                .clone(),
        }
    }
}

pub(crate) enum SubscriptionPhase {
    Backfilling {
        staged: VecDeque<Arc<Event>>,
        max_staged: usize,
    },
    Overflowed,
    Live,
}

pub(crate) struct RelaySubscription {
    pub(crate) key: SubscriptionKey,
    pub(crate) subscription_id: String,
    pub(crate) phase: SubscriptionPhase,
}

/// Result of polling a backfilling subscription for staged live arrivals before going `Live`.
pub(crate) enum StagedBatch {
    /// Additional live events arrived during backfill; deliver these (skipping already-backfilled
    /// IDs) and poll again.
    Events(VecDeque<Arc<Event>>),
    /// No staged events remain; the subscription is now atomically in [`SubscriptionPhase::Live`]
    /// and the caller may drop its temporary deduplication set.
    Live,
    /// Staged buffer exceeded `max_staged`; the subscription has been removed and the caller must
    /// emit `CLOSED` with [`BACKFILL_STAGING_OVERFLOW_REASON`].
    Overflowed,
    /// The subscription was closed, replaced, or its connection disconnected.
    Gone,
}

/// Owns all active connections and their indexed live subscriptions.
pub(crate) struct SubscriptionHub {
    index: FilterIndex<SubscriptionKey>,
    connections: HashMap<ConnectionId, RegisteredConnection>,
    subscriptions: HashMap<SubscriptionKey, RelaySubscription>,
    conn_slots: HashMap<ConnectionId, HashMap<String, SubscriptionSlot>>,
    next_slot: SubscriptionSlot,
    max_staged: usize,
}

impl Default for SubscriptionHub {
    fn default() -> Self {
        Self::new()
    }
}

impl SubscriptionHub {
    pub(crate) fn new() -> Self {
        Self::with_max_staged(DEFAULT_MAX_BACKFILL_STAGED)
    }

    pub(crate) fn with_max_staged(max_staged: usize) -> Self {
        Self {
            index: FilterIndex::new(),
            connections: HashMap::new(),
            subscriptions: HashMap::new(),
            conn_slots: HashMap::new(),
            next_slot: 1,
            max_staged,
        }
    }

    pub(crate) fn register_connection(
        &mut self,
        id: ConnectionId,
        peer_addr: SocketAddr,
        challenge: Option<String>,
        authenticated_pubkeys: Arc<RwLock<BTreeSet<PublicKey>>>,
        outbound: mpsc::Sender<OutboundMessage>,
        disconnect: CancellationToken,
    ) {
        self.connections.insert(
            id,
            RegisteredConnection {
                id,
                peer_addr,
                challenge,
                authenticated_pubkeys,
                outbound,
                disconnect,
            },
        );
        self.conn_slots.entry(id).or_default();
    }

    pub(crate) fn unregister_connection(&mut self, conn_id: ConnectionId) {
        self.connections.remove(&conn_id);
        if let Some(slots) = self.conn_slots.remove(&conn_id) {
            for slot in slots.into_values() {
                let key = (conn_id, slot);
                self.index.remove(&key);
                self.subscriptions.remove(&key);
            }
        }
    }

    /// Registers a new subscription in [`SubscriptionPhase::Backfilling`], replacing any prior
    /// subscription with the same `subscription_id` on `conn_id`.
    pub(crate) fn begin_subscription(
        &mut self,
        conn_id: ConnectionId,
        subscription_id: String,
        filters: Vec<FilterSnapshot>,
    ) -> Option<SubscriptionSlot> {
        if !self.connections.contains_key(&conn_id) {
            return None;
        }
        let slots = self.conn_slots.entry(conn_id).or_default();
        if let Some(old_slot) = slots.remove(&subscription_id) {
            let old_key = (conn_id, old_slot);
            self.index.remove(&old_key);
            self.subscriptions.remove(&old_key);
        }
        let slot = self.next_slot;
        self.next_slot = self.next_slot.wrapping_add(1);
        let key = (conn_id, slot);
        self.index.insert(key, filters);
        self.subscriptions.insert(
            key,
            RelaySubscription {
                key,
                subscription_id: subscription_id.clone(),
                phase: SubscriptionPhase::Backfilling {
                    staged: VecDeque::new(),
                    max_staged: self.max_staged,
                },
            },
        );
        slots.insert(subscription_id, slot);
        Some(slot)
    }

    /// Closes one named subscription on `conn_id`.
    pub(crate) fn close_subscription(
        &mut self,
        conn_id: ConnectionId,
        subscription_id: &str,
    ) -> bool {
        let Some(slot) = self
            .conn_slots
            .get_mut(&conn_id)
            .and_then(|slots| slots.remove(subscription_id))
        else {
            return false;
        };
        let key = (conn_id, slot);
        self.index.remove(&key);
        self.subscriptions.remove(&key);
        true
    }

    /// Removes a specific `(conn_id, slot)` if it is still registered.
    pub(crate) fn remove_slot(&mut self, conn_id: ConnectionId, slot: SubscriptionSlot) -> bool {
        let key = (conn_id, slot);
        let Some(sub) = self.subscriptions.remove(&key) else {
            return false;
        };
        self.index.remove(&key);
        if let Some(slots) = self.conn_slots.get_mut(&conn_id)
            && slots.get(&sub.subscription_id) == Some(&slot)
        {
            slots.remove(&sub.subscription_id);
        }
        true
    }

    /// Whether a backfilling subscription overflowed its staging buffer while querying storage.
    pub(crate) fn is_overflowed(&self, conn_id: ConnectionId, slot: SubscriptionSlot) -> bool {
        matches!(
            self.subscriptions.get(&(conn_id, slot)).map(|s| &s.phase),
            Some(SubscriptionPhase::Overflowed)
        )
    }

    /// Atomically drains any live events staged during backfill, or transitions the subscription
    /// to [`SubscriptionPhase::Live`] once `staged` is empty.
    pub(crate) fn take_staged_or_go_live(
        &mut self,
        conn_id: ConnectionId,
        slot: SubscriptionSlot,
    ) -> StagedBatch {
        let key = (conn_id, slot);
        let Some(sub) = self.subscriptions.get_mut(&key) else {
            return StagedBatch::Gone;
        };
        match &mut sub.phase {
            SubscriptionPhase::Backfilling { staged, .. } => {
                if staged.is_empty() {
                    sub.phase = SubscriptionPhase::Live;
                    StagedBatch::Live
                } else {
                    StagedBatch::Events(std::mem::take(staged))
                }
            }
            SubscriptionPhase::Overflowed => {
                self.remove_slot(conn_id, slot);
                StagedBatch::Overflowed
            }
            SubscriptionPhase::Live => StagedBatch::Live,
        }
    }

    /// Non-blocking live fan-out of an accepted event to all matching subscriptions.
    ///
    /// Slow peers whose bounded outbound channel is full are disconnected and unregistered cleanly
    /// without blocking event ingestion or delivery to healthy peers.
    pub(crate) fn broadcast(&mut self, event: Arc<Event>, policy: &dyn RelayPolicy) {
        let prepared = PreparedEvent::new(&event);
        let matched = self.index.matching(&prepared);
        if matched.is_empty() {
            return;
        }

        let mut slow_connections: BTreeSet<ConnectionId> = BTreeSet::new();
        let mut overflowed_keys: Vec<SubscriptionKey> = Vec::new();
        let mut contexts: HashMap<ConnectionId, ConnectionContext> = HashMap::new();

        for key in matched {
            let (conn_id, _) = key;
            if slow_connections.contains(&conn_id) {
                continue;
            }
            let Some(conn) = self.connections.get(&conn_id) else {
                continue;
            };
            let ctx = contexts.entry(conn_id).or_insert_with(|| conn.context());
            if !policy.can_read_event(ctx, &event) {
                continue;
            }
            let Some(sub) = self.subscriptions.get_mut(&key) else {
                continue;
            };
            match &mut sub.phase {
                SubscriptionPhase::Live => {
                    let message = OutboundMessage::Relay(RelayMessage::Event {
                        subscription_id: sub.subscription_id.clone(),
                        event: (*event).clone(),
                    });
                    if conn.outbound.try_send(message).is_err() {
                        conn.disconnect.cancel();
                        slow_connections.insert(conn_id);
                    }
                }
                SubscriptionPhase::Backfilling { staged, max_staged } => {
                    if staged.len() >= *max_staged {
                        staged.clear();
                        sub.phase = SubscriptionPhase::Overflowed;
                        overflowed_keys.push(sub.key);
                        if conn.outbound.capacity() == 0 {
                            conn.disconnect.cancel();
                            slow_connections.insert(conn_id);
                        }
                    } else {
                        staged.push_back(Arc::clone(&event));
                    }
                }
                SubscriptionPhase::Overflowed => {}
            }
        }

        for key in overflowed_keys {
            self.index.remove(&key);
        }
        for conn_id in slow_connections {
            self.unregister_connection(conn_id);
        }
    }

    #[cfg(test)]
    pub(crate) fn retained_event_count(&self) -> usize {
        self.subscriptions
            .values()
            .map(|sub| match &sub.phase {
                SubscriptionPhase::Backfilling { staged, .. } => staged.len(),
                SubscriptionPhase::Overflowed | SubscriptionPhase::Live => 0,
            })
            .sum()
    }

    #[cfg(test)]
    pub(crate) fn subscription_count(&self) -> usize {
        self.subscriptions.len()
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use fava_primitives::{KIND_TEXT_NOTE, Tags, Timestamp, compute_id};

    use crate::policy::AllowAllPolicy;

    fn peer_addr(port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    }

    fn synthetic_event(seq: u64, kind: u16) -> Arc<Event> {
        let pubkey = PublicKey::from_byte_array([1; 32]);
        let created_at = Timestamp::from_secs(1_700_000_000 + seq);
        let tags = Tags::new();
        let content = format!("msg-{seq}");
        let id = compute_id(&pubkey, &created_at, kind, &tags, &content);
        Arc::new(Event {
            id,
            pubkey,
            created_at,
            kind,
            tags,
            content,
            sig: None,
        })
    }

    #[test]
    fn bounded_memory() {
        let mut hub = SubscriptionHub::new();
        let (tx, mut rx) = mpsc::channel(64);
        let disconnect = CancellationToken::new();
        hub.register_connection(
            1,
            peer_addr(10001),
            None,
            Arc::new(RwLock::new(BTreeSet::new())),
            tx,
            disconnect.clone(),
        );
        let slot = hub
            .begin_subscription(1, "sub-1".into(), vec![FilterSnapshot::new()])
            .unwrap();
        assert!(matches!(
            hub.take_staged_or_go_live(1, slot),
            StagedBatch::Live
        ));

        let total_regular = 6_000_u64;
        let total_ephemeral = 6_000_u64;
        let mut delivered = 0_u64;

        for i in 0..total_regular {
            hub.broadcast(synthetic_event(i, KIND_TEXT_NOTE), &AllowAllPolicy);
            while rx.try_recv().is_ok() {
                delivered += 1;
            }
        }
        for i in 0..total_ephemeral {
            hub.broadcast(synthetic_event(total_regular + i, 20_001), &AllowAllPolicy);
            while rx.try_recv().is_ok() {
                delivered += 1;
            }
        }

        assert_eq!(delivered, total_regular + total_ephemeral);
        assert!(!disconnect.is_cancelled());
        assert_eq!(hub.subscription_count(), 1);
        assert_eq!(hub.retained_event_count(), 0);
    }

    #[test]
    fn backfill_staging_drains_and_overflow_closes_cleanly() {
        let mut hub = SubscriptionHub::with_max_staged(2);
        let (tx, _rx) = mpsc::channel(16);
        let disconnect = CancellationToken::new();
        hub.register_connection(
            1,
            peer_addr(10002),
            None,
            Arc::new(RwLock::new(BTreeSet::new())),
            tx,
            disconnect,
        );

        // Normal staging then transition to Live.
        let slot = hub
            .begin_subscription(1, "s1".into(), vec![FilterSnapshot::new()])
            .unwrap();
        let e1 = synthetic_event(1, KIND_TEXT_NOTE);
        let e2 = synthetic_event(2, KIND_TEXT_NOTE);
        hub.broadcast(Arc::clone(&e1), &AllowAllPolicy);
        hub.broadcast(Arc::clone(&e2), &AllowAllPolicy);
        assert_eq!(hub.retained_event_count(), 2);

        match hub.take_staged_or_go_live(1, slot) {
            StagedBatch::Events(batch) => {
                assert_eq!(batch.len(), 2);
                assert_eq!(batch[0].id, e1.id);
                assert_eq!(batch[1].id, e2.id);
            }
            _ => panic!("expected staged batch"),
        }
        assert!(matches!(
            hub.take_staged_or_go_live(1, slot),
            StagedBatch::Live
        ));
        assert_eq!(hub.retained_event_count(), 0);

        // Overflow past max_staged = 2.
        let slot2 = hub
            .begin_subscription(1, "s2".into(), vec![FilterSnapshot::new()])
            .unwrap();
        hub.broadcast(synthetic_event(3, KIND_TEXT_NOTE), &AllowAllPolicy);
        hub.broadcast(synthetic_event(4, KIND_TEXT_NOTE), &AllowAllPolicy);
        hub.broadcast(synthetic_event(5, KIND_TEXT_NOTE), &AllowAllPolicy);
        assert!(hub.is_overflowed(1, slot2));
        assert_eq!(hub.retained_event_count(), 0);
        assert!(matches!(
            hub.take_staged_or_go_live(1, slot2),
            StagedBatch::Overflowed
        ));
    }

    #[test]
    fn slow_peer_disconnects_without_blocking_healthy_peer() {
        let mut hub = SubscriptionHub::new();
        let (slow_tx, _slow_rx) = mpsc::channel(2);
        let slow_disconnect = CancellationToken::new();
        let (fast_tx, mut fast_rx) = mpsc::channel(16);
        let fast_disconnect = CancellationToken::new();

        hub.register_connection(
            1,
            peer_addr(10003),
            None,
            Arc::new(RwLock::new(BTreeSet::new())),
            slow_tx,
            slow_disconnect.clone(),
        );
        hub.register_connection(
            2,
            peer_addr(10004),
            None,
            Arc::new(RwLock::new(BTreeSet::new())),
            fast_tx,
            fast_disconnect.clone(),
        );

        let s1 = hub
            .begin_subscription(1, "sub".into(), vec![FilterSnapshot::new()])
            .unwrap();
        let s2 = hub
            .begin_subscription(2, "sub".into(), vec![FilterSnapshot::new()])
            .unwrap();
        assert!(matches!(
            hub.take_staged_or_go_live(1, s1),
            StagedBatch::Live
        ));
        assert!(matches!(
            hub.take_staged_or_go_live(2, s2),
            StagedBatch::Live
        ));

        for i in 0..5 {
            hub.broadcast(synthetic_event(i, KIND_TEXT_NOTE), &AllowAllPolicy);
        }

        assert!(slow_disconnect.is_cancelled());
        assert!(!fast_disconnect.is_cancelled());
        assert_eq!(hub.subscription_count(), 1);
        let mut received = 0;
        while fast_rx.try_recv().is_ok() {
            received += 1;
        }
        assert_eq!(received, 5);
    }
}
