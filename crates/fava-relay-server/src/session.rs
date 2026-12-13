//! Per-connection NIP-01 / NIP-42 WebSocket session loop and bounded outbound writer.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use fava_event_model::rules::{
    AdmissionOutcome, VerifyTrust, check_lifecycle_gate, deletion_targets, supersedes, verify_event,
};
use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays, expired,
};
use fava_event_store::{CacheError, EventCache, resolve_deletions};
use fava_primitives::{
    ClientMessage, Coordinate, Event, EventId, FilterSnapshot, KIND_AUTH, PublicKey, RelayMessage,
    Timestamp, WireError, decode_client_message, encode_relay_message, is_ephemeral,
};
use futures_util::{SinkExt, StreamExt};
use hyper::upgrade::Upgraded;
use hyper_util::rt::TokioIo;
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::ServerState;
use crate::auth::{generate_challenge, verify_auth_event};
use crate::hub::{BACKFILL_STAGING_OVERFLOW_REASON, OutboundMessage, StagedBatch};
use crate::policy::{ConnectionContext, ConnectionId, ReadDecision, WriteDecision, WriteEffects};

const GRACEFUL_WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

struct Session {
    id: ConnectionId,
    peer_addr: SocketAddr,
    challenge: Option<String>,
    authenticated_pubkeys: Arc<RwLock<BTreeSet<PublicKey>>>,
    outbound: mpsc::Sender<OutboundMessage>,
    disconnect: CancellationToken,
    state: Arc<ServerState>,
}

impl Session {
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

    async fn send_relay(&self, message: RelayMessage) -> bool {
        tokio::select! {
            biased;
            _ = self.disconnect.cancelled() => false,
            res = self.outbound.send(OutboundMessage::Relay(message)) => res.is_ok(),
        }
    }

    async fn handle_text(&self, raw: &str) -> bool {
        match decode_client_message(raw) {
            Ok(ClientMessage::Event(event)) => self.handle_event(event).await,
            Ok(ClientMessage::Req {
                subscription_id,
                filters,
            }) => self.handle_req(subscription_id, filters).await,
            Ok(ClientMessage::Close { subscription_id }) => {
                self.state
                    .hub
                    .write()
                    .await
                    .close_subscription(self.id, &subscription_id);
                true
            }
            Ok(ClientMessage::Auth(event)) => self.handle_auth(event).await,
            Err(wire_err) => self.handle_wire_error(raw, wire_err).await,
        }
    }

    async fn handle_wire_error(&self, raw: &str, error: WireError) -> bool {
        let is_req_filter_error = match error {
            WireError::EmptyFilters => true,
            WireError::InvalidField {
                message_type: "REQ",
                index,
                ..
            } => index >= 2,
            _ => false,
        };
        if is_req_filter_error && let Some(subscription_id) = extract_req_subscription_id(raw) {
            return self
                .send_relay(RelayMessage::Closed {
                    subscription_id,
                    message: format!("invalid: {error}"),
                })
                .await;
        }
        self.send_relay(RelayMessage::Notice {
            message: format!("invalid: {error}"),
        })
        .await
    }

    async fn send_outcome(&self, event_id: EventId, outcome: AdmissionOutcome) -> bool {
        let (accepted, message) = outcome.ok_reply();
        self.send_relay(RelayMessage::Ok {
            event_id,
            accepted,
            message,
        })
        .await
    }

    async fn handle_event(&self, event: Event) -> bool {
        let event_id = event.id;

        // Kind 22242 authentication events must never be accepted via EVENT, stored, or broadcast.
        if event.kind == KIND_AUTH {
            return self
                .send_relay(RelayMessage::Ok {
                    event_id,
                    accepted: false,
                    message: "invalid: kind 22242 authentication events must be sent via AUTH"
                        .to_owned(),
                })
                .await;
        }

        // Always verify untrusted peer event ID and BIP-340 signature.
        if let Err(err) = verify_event(&event, VerifyTrust::Untrusted) {
            return self
                .send_outcome(event_id, AdmissionOutcome::Invalid(err))
                .await;
        }

        let ctx = self.context();

        // Ephemeral events never acquire the admission mutex, persist to storage, or invoke on_stored.
        if is_ephemeral(event.kind) {
            if let WriteDecision::Reject(reason) = self.state.policy.on_write(&ctx, &event).await {
                return self
                    .send_outcome(event_id, AdmissionOutcome::Rejected(reason))
                    .await;
            }
            if expired(&event, Timestamp::now()) {
                return self.send_outcome(event_id, AdmissionOutcome::Expired).await;
            }
            self.state
                .hub
                .write()
                .await
                .broadcast(Arc::new(event), self.state.policy.as_ref());
            return self
                .send_outcome(event_id, AdmissionOutcome::Ephemeral)
                .await;
        }

        // Serialize stored check-then-write admission and post-storage effects across peers.
        let _admission = self.state.admission.lock().await;
        if let WriteDecision::Reject(reason) = self.state.policy.on_write(&ctx, &event).await {
            drop(_admission);
            return self
                .send_outcome(event_id, AdmissionOutcome::Rejected(reason))
                .await;
        }

        let event = Arc::new(event);
        let trigger_change =
            match prepare_stored_event(Arc::clone(&self.state.store), Arc::clone(&event)).await {
                Ok(change) => change,
                Err(outcome) => {
                    drop(_admission);
                    return self.send_outcome(event_id, outcome).await;
                }
            };

        let effects = match self.state.policy.on_stored(&ctx, &event).await {
            Ok(effects) => effects,
            Err(reason) => {
                drop(_admission);
                return self
                    .send_outcome(event_id, AdmissionOutcome::Rejected(reason))
                    .await;
            }
        };

        let emitted_to_broadcast = match commit_stored_with_effects(
            Arc::clone(&self.state.store),
            trigger_change,
            effects,
        )
        .await
        {
            Ok(events) => events,
            Err(outcome) => {
                drop(_admission);
                return self.send_outcome(event_id, outcome).await;
            }
        };

        {
            let mut hub = self.state.hub.write().await;
            hub.broadcast(Arc::clone(&event), self.state.policy.as_ref());
            for emitted in emitted_to_broadcast {
                hub.broadcast(emitted, self.state.policy.as_ref());
            }
        }
        drop(_admission);

        self.send_outcome(event_id, AdmissionOutcome::Stored).await
    }

    async fn handle_req(&self, subscription_id: String, filters: Vec<FilterSnapshot>) -> bool {
        let ctx = self.context();
        if let ReadDecision::Close(reason) = self
            .state
            .policy
            .on_req(&ctx, &subscription_id, &filters)
            .await
        {
            self.state
                .hub
                .write()
                .await
                .close_subscription(self.id, &subscription_id);
            return self
                .send_relay(RelayMessage::Closed {
                    subscription_id,
                    message: reason,
                })
                .await;
        }

        // Register in FilterIndex (Backfilling phase) before reading storage so no live arrival is
        // lost in the gap between history lookup and live delivery.
        let Some(slot) = self.state.hub.write().await.begin_subscription(
            self.id,
            subscription_id.clone(),
            filters.clone(),
        ) else {
            return false;
        };

        // Query storage only for filters without `limit: 0`.
        let query_filters: Vec<FilterSnapshot> = filters
            .into_iter()
            .filter(|filter| filter.limit != Some(0))
            .collect();

        let historical = if query_filters.is_empty() {
            Vec::new()
        } else {
            let store = Arc::clone(&self.state.store);
            let result = tokio::task::spawn_blocking(move || store.query(&query_filters, None))
                .await
                .unwrap_or_else(|err| Err(CacheError(err.to_string())));
            match result {
                Ok(records) => records,
                Err(cache_err) => {
                    self.state.hub.write().await.remove_slot(self.id, slot);
                    return self
                        .send_relay(RelayMessage::Closed {
                            subscription_id,
                            message: format!("error: {cache_err}"),
                        })
                        .await;
                }
            }
        };

        // Check whether staging overflowed while storage was queried.
        if self.state.hub.read().await.is_overflowed(self.id, slot) {
            self.state.hub.write().await.remove_slot(self.id, slot);
            return self
                .send_relay(RelayMessage::Closed {
                    subscription_id,
                    message: BACKFILL_STAGING_OVERFLOW_REASON.to_owned(),
                })
                .await;
        }

        // Emit visible historical events, tracking backfilled IDs only for the duration of the
        // handoff to Live.
        let mut seen_ids: HashSet<EventId> = HashSet::with_capacity(historical.len());
        for record in historical {
            if !self.state.policy.can_read_event(&ctx, &record.event) {
                continue;
            }
            seen_ids.insert(record.event.id);
            if !self
                .send_relay(RelayMessage::Event {
                    subscription_id: subscription_id.clone(),
                    event: (*record.event).clone(),
                })
                .await
            {
                return false;
            }
        }

        if self.state.hub.read().await.is_overflowed(self.id, slot) {
            self.state.hub.write().await.remove_slot(self.id, slot);
            return self
                .send_relay(RelayMessage::Closed {
                    subscription_id,
                    message: BACKFILL_STAGING_OVERFLOW_REASON.to_owned(),
                })
                .await;
        }

        if !self
            .send_relay(RelayMessage::Eose {
                subscription_id: subscription_id.clone(),
            })
            .await
        {
            return false;
        }

        // Drain any live events staged during backfill, skipping already-emitted IDs, then
        // atomically flip to Live and drop `seen_ids` so zero event IDs are retained post-EOSE.
        loop {
            let batch = self
                .state
                .hub
                .write()
                .await
                .take_staged_or_go_live(self.id, slot);
            match batch {
                StagedBatch::Events(staged) => {
                    for event in staged {
                        if seen_ids.contains(&event.id) {
                            continue;
                        }
                        if !self.state.policy.can_read_event(&ctx, &event) {
                            continue;
                        }
                        if !self
                            .send_relay(RelayMessage::Event {
                                subscription_id: subscription_id.clone(),
                                event: (*event).clone(),
                            })
                            .await
                        {
                            return false;
                        }
                    }
                }
                StagedBatch::Live => return true,
                StagedBatch::Overflowed => {
                    return self
                        .send_relay(RelayMessage::Closed {
                            subscription_id,
                            message: BACKFILL_STAGING_OVERFLOW_REASON.to_owned(),
                        })
                        .await;
                }
                StagedBatch::Gone => return true,
            }
        }
    }

    async fn handle_auth(&self, event: Event) -> bool {
        let event_id = event.id;
        let (Some(auth_cfg), Some(expected_challenge)) = (&self.state.auth, &self.challenge) else {
            return self
                .send_relay(RelayMessage::Ok {
                    event_id,
                    accepted: false,
                    message: "invalid: relay does not have NIP-42 AUTH enabled".to_owned(),
                })
                .await;
        };

        let expected_relay = auth_cfg.relay_url.as_ref().unwrap_or(&self.state.bound_url);

        match verify_auth_event(
            &event,
            expected_challenge,
            expected_relay,
            auth_cfg.freshness_window,
            Timestamp::now(),
        ) {
            Ok(()) => {
                self.authenticated_pubkeys
                    .write()
                    .expect("authenticated_pubkeys lock poisoned")
                    .insert(event.pubkey);
                self.send_relay(RelayMessage::Ok {
                    event_id,
                    accepted: true,
                    message: String::new(),
                })
                .await
            }
            Err(reason) => {
                self.send_relay(RelayMessage::Ok {
                    event_id,
                    accepted: false,
                    message: reason,
                })
                .await
            }
        }
    }
}

#[derive(Default)]
struct BatchOverlay {
    coordinates: HashMap<Coordinate, CoordinateState>,
    live_ids: HashSet<EventId>,
    deleted_ids: HashSet<EventId>,
    deleted_markers: HashSet<(EventId, PublicKey)>,
}

impl BatchOverlay {
    fn record_change(&mut self, change: &EventChange) {
        if let Some(record) = &change.event {
            let id = record.id();
            self.deleted_ids.remove(&id);
            self.live_ids.insert(id);
            if !change.superseded
                && let Some(coord) = record.event.coordinate()
            {
                let rank = EventRank::of(&record.event);
                let state = self.coordinates.entry(coord).or_default();
                if state.latest.is_none_or(|prev| rank.newer_than(prev)) {
                    state.latest = Some(rank);
                }
            }
        }
        for id in change.deletes.iter().chain(&change.replaces) {
            self.live_ids.remove(id);
            self.deleted_ids.insert(*id);
        }
        for target in &change.mark_deleted {
            match target {
                DeletionTarget::Id { id, author } => {
                    self.deleted_markers.insert((*id, *author));
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    let state = self.coordinates.entry(coordinate.clone()).or_default();
                    state.deleted_before =
                        Some(state.deleted_before.map_or(*before, |old| old.max(*before)));
                }
            }
        }
    }
}

fn prepare_stored_event_sync(
    store: &dyn EventCache,
    event: &Arc<Event>,
) -> Result<EventChange, AdmissionOutcome> {
    prepare_stored_event_with_overlay(store, &BatchOverlay::default(), event)
}

fn prepare_stored_event_with_overlay(
    store: &dyn EventCache,
    overlay: &BatchOverlay,
    event: &Arc<Event>,
) -> Result<EventChange, AdmissionOutcome> {
    let now = Timestamp::now();
    let coordinate = event.coordinate();
    let coord_state = match &coordinate {
        Some(coord) => {
            let mut state = store
                .latest(coord)
                .map_err(|err| AdmissionOutcome::StorageError(err.0))?;
            if let Some(pending) = overlay.coordinates.get(coord) {
                if let Some(rank) = pending.latest
                    && state.latest.is_none_or(|known| rank.newer_than(known))
                {
                    state.latest = Some(rank);
                }
                if let Some(cutoff) = pending.deleted_before {
                    state.deleted_before =
                        Some(state.deleted_before.map_or(cutoff, |old| old.max(cutoff)));
                }
            }
            Some(state)
        }
        None => None,
    };
    let exists = if coordinate.is_some() {
        false
    } else if overlay.live_ids.contains(&event.id) {
        true
    } else if overlay.deleted_ids.contains(&event.id) {
        false
    } else {
        !store
            .query(&[FilterSnapshot::new().id(event.id)], None)
            .map_err(|err| AdmissionOutcome::StorageError(err.0))?
            .is_empty()
    };
    let id_deleted = overlay.deleted_markers.contains(&(event.id, event.pubkey))
        || store
            .is_deleted(&event.id, &event.pubkey)
            .map_err(|err| AdmissionOutcome::StorageError(err.0))?;

    check_lifecycle_gate(event, now, exists, id_deleted, coord_state.as_ref())?;

    let mut replaces = Vec::new();
    if let Some(known) = coord_state.as_ref().and_then(|state| state.latest)
        && supersedes(event, known)
    {
        replaces.push(known.id);
    }

    let mark_deleted = deletion_targets(event);
    let deletes = if mark_deleted.is_empty() {
        Vec::new()
    } else {
        resolve_deletions(store, &mark_deleted)
            .map_err(|err| AdmissionOutcome::StorageError(err.0))?
    };

    Ok(EventChange {
        event: Some(EventWithRelays {
            event: Arc::clone(event),
            relays: BTreeSet::new(),
        }),
        replaces,
        deletes,
        mark_deleted,
        ..Default::default()
    })
}

async fn prepare_stored_event(
    store: Arc<dyn EventCache>,
    event: Arc<Event>,
) -> Result<EventChange, AdmissionOutcome> {
    match tokio::task::spawn_blocking(move || prepare_stored_event_sync(store.as_ref(), &event))
        .await
    {
        Ok(res) => res,
        Err(join_err) => Err(AdmissionOutcome::StorageError(join_err.to_string())),
    }
}

enum ReadyEmitted {
    Ephemeral(Arc<Event>),
    Stored(Arc<Event>, EventChange),
}

async fn commit_stored_with_effects(
    store: Arc<dyn EventCache>,
    mut trigger_change: EventChange,
    effects: WriteEffects,
) -> Result<Vec<Arc<Event>>, AdmissionOutcome> {
    let result =
        tokio::task::spawn_blocking(move || -> Result<Vec<Arc<Event>>, AdmissionOutcome> {
            let WriteEffects {
                emit,
                delete_ids,
                mark_deleted,
            } = effects;

            if !delete_ids.is_empty() || !mark_deleted.is_empty() {
                let covered_ids: HashSet<EventId> = delete_ids.iter().copied().collect();
                let unresolved_targets: Vec<DeletionTarget> = mark_deleted
                    .iter()
                    .filter(|target| match target {
                        DeletionTarget::Id { id, .. } => !covered_ids.contains(id),
                        DeletionTarget::Coordinate { .. } => true,
                    })
                    .cloned()
                    .collect();

                let resolved = if unresolved_targets.is_empty() {
                    Vec::new()
                } else {
                    resolve_deletions(store.as_ref(), &unresolved_targets)
                        .map_err(|err| AdmissionOutcome::StorageError(err.0))?
                };

                let mut deletes: BTreeSet<EventId> =
                    trigger_change.deletes.iter().copied().collect();
                deletes.extend(delete_ids);
                deletes.extend(resolved);
                trigger_change.deletes = deletes.into_iter().collect();

                let mut merged_mark_deleted: BTreeSet<DeletionTarget> =
                    trigger_change.mark_deleted.iter().cloned().collect();
                merged_mark_deleted.extend(mark_deleted);
                trigger_change.mark_deleted = merged_mark_deleted.into_iter().collect();
            }

            let mut ready = Vec::with_capacity(emit.len());
            if !emit.is_empty() {
                let mut overlay = BatchOverlay::default();
                overlay.record_change(&trigger_change);
                let now = Timestamp::now();

                for emitted in emit {
                    if emitted.kind == KIND_AUTH
                        || verify_event(&emitted, VerifyTrust::Untrusted).is_err()
                    {
                        continue;
                    }
                    let emitted = Arc::new(emitted);
                    if is_ephemeral(emitted.kind) {
                        if !expired(&emitted, now) {
                            ready.push(ReadyEmitted::Ephemeral(emitted));
                        }
                        continue;
                    }

                    match prepare_stored_event_with_overlay(store.as_ref(), &overlay, &emitted) {
                        Ok(change) => {
                            overlay.record_change(&change);
                            ready.push(ReadyEmitted::Stored(emitted, change));
                        }
                        Err(err @ AdmissionOutcome::StorageError(_)) => return Err(err),
                        Err(_) => {}
                    }
                }
            }

            store.write(&trigger_change);

            let mut to_broadcast = Vec::with_capacity(ready.len());
            for item in ready {
                match item {
                    ReadyEmitted::Ephemeral(ev) => to_broadcast.push(ev),
                    ReadyEmitted::Stored(ev, change) => {
                        store.write(&change);
                        to_broadcast.push(ev);
                    }
                }
            }
            Ok(to_broadcast)
        })
        .await;

    match result {
        Ok(res) => res,
        Err(join_err) => Err(AdmissionOutcome::StorageError(join_err.to_string())),
    }
}

fn extract_req_subscription_id(raw: &str) -> Option<String> {
    let values: Vec<serde_json::Value> = serde_json::from_str(raw).ok()?;
    if values.first()?.as_str()? != "REQ" {
        return None;
    }
    let sub_id = values.get(1)?.as_str()?;
    (!sub_id.is_empty()).then(|| sub_id.to_owned())
}

/// Runs one upgraded WebSocket peer session until disconnect, slow-peer eviction, or server
/// shutdown.
pub(crate) async fn run_session(
    ws: WebSocketStream<TokioIo<Upgraded>>,
    peer_addr: SocketAddr,
    state: Arc<ServerState>,
) {
    let conn_id = state.next_conn_id.fetch_add(1, Ordering::Relaxed);
    let challenge = state.auth.as_ref().map(|_| generate_challenge());
    let authenticated_pubkeys = Arc::new(RwLock::new(BTreeSet::new()));
    let (outbound_tx, mut outbound_rx) =
        mpsc::channel::<OutboundMessage>(state.peer_queue_capacity);
    let disconnect = state.shutdown.child_token();

    state.hub.write().await.register_connection(
        conn_id,
        peer_addr,
        challenge.clone(),
        Arc::clone(&authenticated_pubkeys),
        outbound_tx.clone(),
        disconnect.clone(),
    );

    // Queue NIP-42 AUTH challenge as the very first frame on the connection when enabled.
    if let Some(ref challenge_value) = challenge {
        let _ = outbound_tx.try_send(OutboundMessage::Relay(RelayMessage::Auth {
            challenge: challenge_value.clone(),
        }));
    }

    let (mut ws_sink, mut ws_stream) = ws.split();

    let writer_disconnect = disconnect.clone();
    let writer = tokio::spawn(async move {
        loop {
            let outbound = tokio::select! {
                biased;
                _ = writer_disconnect.cancelled() => break,
                next = outbound_rx.recv() => match next {
                    Some(message) => message,
                    None => break,
                },
            };

            let ws_frame = match outbound {
                OutboundMessage::Relay(relay_msg) => match encode_relay_message(&relay_msg) {
                    Ok(text) => Message::Text(text.into()),
                    Err(_) => continue,
                },
                OutboundMessage::Pong(payload) => Message::Pong(payload),
            };

            let send_result = tokio::select! {
                biased;
                _ = writer_disconnect.cancelled() => break,
                res = ws_sink.send(ws_frame) => res,
            };
            if send_result.is_err() {
                writer_disconnect.cancel();
                break;
            }
        }
    });

    let session = Session {
        id: conn_id,
        peer_addr,
        challenge,
        authenticated_pubkeys,
        outbound: outbound_tx,
        disconnect: disconnect.clone(),
        state: Arc::clone(&state),
    };

    loop {
        let incoming = tokio::select! {
            biased;
            _ = session.disconnect.cancelled() => break,
            frame = ws_stream.next() => frame,
        };
        match incoming {
            Some(Ok(Message::Text(text))) => {
                if !session.handle_text(text.as_str()).await {
                    break;
                }
            }
            Some(Ok(Message::Binary(_))) => {
                if !session
                    .send_relay(RelayMessage::Notice {
                        message: "invalid: binary WebSocket frames are not supported".to_owned(),
                    })
                    .await
                {
                    break;
                }
            }
            Some(Ok(Message::Ping(payload))) => {
                let _ = session.outbound.try_send(OutboundMessage::Pong(payload));
            }
            Some(Ok(Message::Pong(_))) => {}
            Some(Ok(Message::Close(_))) | None => break,
            Some(Ok(Message::Frame(_))) => {}
            Some(Err(_)) => {
                session.disconnect.cancel();
                break;
            }
        }
    }

    // Unregister from hub first (dropping hub's sender clone), then drop session's sender so a
    // normal client disconnect flushes any queued replies before closing.
    state.hub.write().await.unregister_connection(conn_id);
    drop(session);

    if disconnect.is_cancelled() {
        let _ = writer.await;
    } else if tokio::time::timeout(GRACEFUL_WRITER_DRAIN_TIMEOUT, writer)
        .await
        .is_err()
    {
        disconnect.cancel();
    }
}

#[cfg(test)]
mod tests {
    use std::fmt;
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    use fava_event_builder::EventBuilder;
    use fava_event_store::{EventStore, StoreBackend};
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_primitives::{
        KIND_TEXT_NOTE, Signature, Tag, decode_relay_message, encode_client_message,
    };
    use fava_test_support::TestAccount;
    use tokio_tungstenite::connect_async;

    use super::*;
    use crate::{RelayInfo, RelayPolicy, RelayServer};

    async fn signed(
        account: &TestAccount,
        kind: u16,
        content: &str,
        created_at: u64,
        tags: Vec<Tag>,
    ) -> Event {
        account
            .sign(
                EventBuilder::new()
                    .kind(kind)
                    .set_content(content)
                    .add_tags(tags)
                    .created_at(Timestamp::from_secs(created_at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await
    }

    struct FilteringEffectsPolicy {
        emitted: Vec<Event>,
        calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl RelayPolicy for FilteringEffectsPolicy {
        async fn on_stored(
            &self,
            _ctx: &ConnectionContext,
            event: &Event,
        ) -> Result<WriteEffects, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if event.content == "trigger" {
                Ok(WriteEffects {
                    emit: self.emitted.clone(),
                    ..Default::default()
                })
            } else {
                Ok(WriteEffects::default())
            }
        }
    }

    #[tokio::test]
    async fn write_effects_emit_skips_auth_invalid_expired_and_duplicate_events() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");
        let backend = MemoryStoreBackend::unbounded();
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));

        let existing = signed(&relay, KIND_TEXT_NOTE, "existing", 100, vec![]).await;
        store.write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(existing.clone()),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        });
        store.flush();

        let auth_ev = signed(
            &relay,
            KIND_AUTH,
            "",
            100,
            vec![
                Tag::custom("challenge", ["c"]),
                Tag::custom("relay", ["ws://127.0.0.1"]),
            ],
        )
        .await;
        let mut unsigned_ev = signed(&relay, KIND_TEXT_NOTE, "unsigned", 101, vec![]).await;
        unsigned_ev.sig = None;
        let mut bad_sig_ev = signed(&relay, KIND_TEXT_NOTE, "badsig", 102, vec![]).await;
        bad_sig_ev.sig = Some(Signature::from_byte_array([0x55; 64]));
        let expired_ev = signed(
            &relay,
            KIND_TEXT_NOTE,
            "expired",
            103,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        )
        .await;
        let valid_stored = signed(&relay, KIND_TEXT_NOTE, "valid-stored", 104, vec![]).await;
        let valid_ephem = signed(
            &relay,
            20_001,
            "valid-ephem",
            Timestamp::now().as_secs(),
            vec![],
        )
        .await;

        let calls = Arc::new(AtomicUsize::new(0));
        let policy = FilteringEffectsPolicy {
            emitted: vec![
                auth_ev,
                unsigned_ev,
                bad_sig_ev,
                expired_ev,
                existing.clone(),
                valid_stored.clone(),
                valid_ephem.clone(),
            ],
            calls: Arc::clone(&calls),
        };

        let handle = RelayServer::builder(Arc::clone(&store))
            .policy(policy)
            .build()
            .bind("127.0.0.1:0")
            .await
            .unwrap();

        let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
        let req = encode_client_message(&ClientMessage::Req {
            subscription_id: "sub".into(),
            filters: vec![FilterSnapshot::new().since(Timestamp::from_secs(104))],
        })
        .unwrap();
        ws.send(Message::Text(req.into())).await.unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected EOSE");
            };
            if matches!(
                decode_relay_message(txt.as_str()).unwrap(),
                Some(RelayMessage::Eose { .. })
            ) {
                break;
            }
        }

        let trigger = signed(&alice, KIND_TEXT_NOTE, "trigger", 105, vec![]).await;
        let frame = encode_client_message(&ClientMessage::Event(trigger.clone())).unwrap();
        ws.send(Message::Text(frame.into())).await.unwrap();

        let mut received_ids = Vec::new();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected OK");
            };
            match decode_relay_message(txt.as_str()).unwrap() {
                Some(RelayMessage::Event { event, .. }) => received_ids.push(event.id),
                Some(RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                }) if event_id == trigger.id => {
                    assert!(accepted);
                    assert_eq!(message, "");
                    break;
                }
                _ => {}
            }
        }

        assert_eq!(
            received_ids,
            vec![trigger.id, valid_stored.id, valid_ephem.id]
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        store.flush();
        assert_eq!(store.count().unwrap(), 3); // existing + trigger + valid_stored

        drop(ws);
        handle.shutdown().await;
    }

    #[tokio::test]
    async fn on_stored_is_skipped_for_deleted_events() {
        let alice = TestAccount::new("alice");
        let backend = MemoryStoreBackend::unbounded();
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));

        let victim = signed(&alice, KIND_TEXT_NOTE, "deleted-note", 100, vec![]).await;
        store.write(&EventChange {
            mark_deleted: vec![DeletionTarget::Id {
                id: victim.id,
                author: victim.pubkey,
            }],
            ..Default::default()
        });
        store.flush();

        let calls = Arc::new(AtomicUsize::new(0));
        let policy = FilteringEffectsPolicy {
            emitted: Vec::new(),
            calls: Arc::clone(&calls),
        };
        let handle = RelayServer::builder(Arc::clone(&store))
            .policy(policy)
            .build()
            .bind("127.0.0.1:0")
            .await
            .unwrap();

        let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
        let frame = encode_client_message(&ClientMessage::Event(victim.clone())).unwrap();
        ws.send(Message::Text(frame.into())).await.unwrap();

        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected OK");
            };
            if let Some(RelayMessage::Ok {
                event_id,
                accepted,
                message,
            }) = decode_relay_message(txt.as_str()).unwrap()
                && event_id == victim.id
            {
                assert!(!accepted);
                assert!(message.starts_with("blocked:"));
                break;
            }
        }

        assert_eq!(calls.load(Ordering::SeqCst), 0);
        drop(ws);
        handle.shutdown().await;
    }

    #[test]
    fn builder_merges_supported_nips_regardless_of_call_order() {
        struct CustomNipPolicy;
        impl RelayPolicy for CustomNipPolicy {
            fn supported_nips(&self) -> &[u16] {
                &[77, 11]
            }
        }

        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
        let empty_info = || RelayInfo {
            supported_nips: Vec::new(),
            ..Default::default()
        };

        let first = RelayServer::builder(Arc::clone(&store))
            .info(empty_info())
            .policy(CustomNipPolicy)
            .build();
        let second = RelayServer::builder(store)
            .policy(CustomNipPolicy)
            .info(empty_info())
            .build();

        assert_eq!(first.info.unwrap().supported_nips, vec![1, 9, 11, 40, 77]);
        assert_eq!(second.info.unwrap().supported_nips, vec![1, 9, 11, 40, 77]);
    }

    #[derive(Debug)]
    struct TestBackendError(&'static str);

    impl fmt::Display for TestBackendError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for TestBackendError {}

    #[derive(Clone)]
    struct RecordingFaultBackend {
        inner: MemoryStoreBackend,
        writes: Arc<StdMutex<Vec<EventChange>>>,
        reads: Arc<AtomicUsize>,
        fail_read_after_on_stored: Arc<AtomicBool>,
        fail_latest_kind: Arc<StdMutex<Option<u16>>>,
    }

    impl RecordingFaultBackend {
        fn new() -> Self {
            Self {
                inner: MemoryStoreBackend::unbounded(),
                writes: Arc::new(StdMutex::new(Vec::new())),
                reads: Arc::new(AtomicUsize::new(0)),
                fail_read_after_on_stored: Arc::new(AtomicBool::new(false)),
                fail_latest_kind: Arc::new(StdMutex::new(None)),
            }
        }
    }

    impl StoreBackend for RecordingFaultBackend {
        type Error = TestBackendError;

        fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
            self.writes.lock().unwrap().push(change.clone());
            self.inner.write(change).map_err(|never| match never {})
        }

        fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
            self.inner
                .stop(stopped, unmark)
                .map_err(|never| match never {})
        }

        fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            if self.fail_read_after_on_stored.load(Ordering::SeqCst) {
                return Err(TestBackendError("injected read error"));
            }
            self.inner.read(filters).map_err(|never| match never {})
        }

        fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
            if *self.fail_latest_kind.lock().unwrap() == Some(coordinate.kind) {
                return Err(TestBackendError("injected latest failure"));
            }
            self.inner
                .latest(coordinate)
                .map_err(|never| match never {})
        }

        fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
            self.inner
                .is_deleted(id, author)
                .map_err(|never| match never {})
        }

        fn count(&self) -> Result<u64, Self::Error> {
            self.inner.count().map_err(|never| match never {})
        }
    }

    struct CustomEffectsPolicy {
        effects: WriteEffects,
        on_stored_ran: Arc<AtomicBool>,
        fail_read_flag: Option<Arc<AtomicBool>>,
    }

    #[async_trait::async_trait]
    impl RelayPolicy for CustomEffectsPolicy {
        async fn on_stored(
            &self,
            _ctx: &ConnectionContext,
            event: &Event,
        ) -> Result<WriteEffects, String> {
            self.on_stored_ran.store(true, Ordering::SeqCst);
            if let Some(flag) = &self.fail_read_flag {
                flag.store(true, Ordering::SeqCst);
            }
            if event.content == "trigger" {
                Ok(self.effects.clone())
            } else {
                Ok(WriteEffects::default())
            }
        }
    }

    #[tokio::test]
    async fn write_effects_commits_trigger_and_deletions_in_single_store_write() {
        let alice = TestAccount::new("alice");
        let backend = RecordingFaultBackend::new();
        let writes = Arc::clone(&backend.writes);
        let reads = Arc::clone(&backend.reads);
        let fail_read_flag = Arc::clone(&backend.fail_read_after_on_stored);
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));

        let victim_a = signed(&alice, KIND_TEXT_NOTE, "victim-a", 100, vec![]).await;
        let victim_b = signed(&alice, KIND_TEXT_NOTE, "victim-b", 101, vec![]).await;
        for victim in [&victim_a, &victim_b] {
            store.write(&EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(victim.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            });
        }
        store.flush();
        writes.lock().unwrap().clear();
        reads.store(0, Ordering::SeqCst);

        let policy = CustomEffectsPolicy {
            effects: WriteEffects {
                emit: Vec::new(),
                delete_ids: vec![victim_a.id, victim_b.id],
                mark_deleted: vec![
                    DeletionTarget::Id {
                        id: victim_a.id,
                        author: victim_a.pubkey,
                    },
                    DeletionTarget::Id {
                        id: victim_b.id,
                        author: victim_b.pubkey,
                    },
                ],
            },
            on_stored_ran: Arc::new(AtomicBool::new(false)),
            fail_read_flag: Some(fail_read_flag),
        };
        let handle = RelayServer::builder(Arc::clone(&store))
            .policy(policy)
            .build()
            .bind("127.0.0.1:0")
            .await
            .unwrap();

        let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
        let trigger = signed(&alice, KIND_TEXT_NOTE, "trigger", 102, vec![]).await;
        let frame = encode_client_message(&ClientMessage::Event(trigger.clone())).unwrap();
        ws.send(Message::Text(frame.into())).await.unwrap();

        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected OK");
            };
            if let Some(RelayMessage::Ok {
                event_id,
                accepted,
                message,
            }) = decode_relay_message(txt.as_str()).unwrap()
                && event_id == trigger.id
            {
                assert!(accepted, "unexpected failure: {message}");
                assert_eq!(message, "");
                break;
            }
        }

        drop(ws);
        handle.shutdown().await;

        let recorded = writes.lock().unwrap();
        assert_eq!(recorded.len(), 1, "expected a single atomic store.write");
        let change = &recorded[0];
        assert_eq!(
            change.event.as_ref().map(EventWithRelays::id),
            Some(trigger.id)
        );
        assert!(change.deletes.contains(&victim_a.id));
        assert!(change.deletes.contains(&victim_b.id));
        assert_eq!(change.mark_deleted.len(), 2);
        // Only the initial prepare_stored_event read ran; commit_stored_with_effects skipped resolve_deletions.
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn storage_error_preparing_emitted_event_aborts_trigger_commit_and_broadcast() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");
        let backend = RecordingFaultBackend::new();
        let writes = Arc::clone(&backend.writes);
        let fail_latest_kind = Arc::clone(&backend.fail_latest_kind);
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));

        let existing = signed(&alice, KIND_TEXT_NOTE, "existing", 100, vec![]).await;
        store.write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(existing.clone()),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        });
        store.flush();
        writes.lock().unwrap().clear();

        let emitted_addr =
            signed(&relay, 30_000, "state", 101, vec![Tag::identifier("room")]).await;
        let emitted_ephem =
            signed(&relay, 20_001, "ephem", Timestamp::now().as_secs(), vec![]).await;
        let policy = CustomEffectsPolicy {
            effects: WriteEffects {
                emit: vec![emitted_addr, emitted_ephem],
                delete_ids: vec![existing.id],
                mark_deleted: vec![DeletionTarget::Id {
                    id: existing.id,
                    author: existing.pubkey,
                }],
            },
            on_stored_ran: Arc::new(AtomicBool::new(false)),
            fail_read_flag: None,
        };

        let handle = RelayServer::builder(Arc::clone(&store))
            .policy(policy)
            .build()
            .bind("127.0.0.1:0")
            .await
            .unwrap();

        let (mut watcher, _) = connect_async(handle.url().as_str()).await.unwrap();
        let req = encode_client_message(&ClientMessage::Req {
            subscription_id: "watch".into(),
            filters: vec![FilterSnapshot::new().since(Timestamp::from_secs(101))],
        })
        .unwrap();
        watcher.send(Message::Text(req.into())).await.unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = watcher.next().await else {
                panic!("expected EOSE");
            };
            if matches!(
                decode_relay_message(txt.as_str()).unwrap(),
                Some(RelayMessage::Eose { .. })
            ) {
                break;
            }
        }

        *fail_latest_kind.lock().unwrap() = Some(30_000);

        let (mut sender, _) = connect_async(handle.url().as_str()).await.unwrap();
        let trigger = signed(&alice, KIND_TEXT_NOTE, "trigger", 102, vec![]).await;
        let frame = encode_client_message(&ClientMessage::Event(trigger.clone())).unwrap();
        sender.send(Message::Text(frame.into())).await.unwrap();

        loop {
            let Some(Ok(Message::Text(txt))) = sender.next().await else {
                panic!("expected OK");
            };
            if let Some(RelayMessage::Ok {
                event_id,
                accepted,
                message,
            }) = decode_relay_message(txt.as_str()).unwrap()
                && event_id == trigger.id
            {
                assert!(!accepted);
                assert!(
                    message.starts_with("error:"),
                    "unexpected message: {message}"
                );
                break;
            }
        }

        let leaked = tokio::time::timeout(Duration::from_millis(100), watcher.next()).await;
        assert!(leaked.is_err(), "aborted event must not broadcast");

        drop(sender);
        drop(watcher);
        handle.shutdown().await;

        assert!(
            writes.lock().unwrap().is_empty(),
            "aborted commit must not write"
        );
        assert_eq!(store.count().unwrap(), 1);
        assert!(!store.is_deleted(&existing.id, &existing.pubkey).unwrap());
    }
}
