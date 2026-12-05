//! Per-connection NIP-01 / NIP-42 WebSocket session loop and bounded outbound writer.

use std::collections::{BTreeSet, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use fava_event_model::rules::{
    AdmissionOutcome, VerifyTrust, check_lifecycle_gate, deletion_targets, supersedes,
    verify_event,
};
use fava_event_model::{EventChange, EventWithRelays, expired};
use fava_event_store::{CacheError, EventCache, resolve_deletions};
use fava_primitives::{
    ClientMessage, Event, EventId, FilterSnapshot, KIND_AUTH, PublicKey, RelayMessage, Timestamp,
    WireError, decode_client_message, encode_relay_message, is_ephemeral,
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
use crate::policy::{ConnectionContext, ConnectionId, ReadDecision, WriteDecision};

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
        if is_req_filter_error
            && let Some(subscription_id) = extract_req_subscription_id(raw)
        {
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
            let (accepted, message) = AdmissionOutcome::Invalid(err).ok_reply();
            return self
                .send_relay(RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                })
                .await;
        }

        // Evaluate caller-supplied write policy.
        let ctx = self.context();
        if let WriteDecision::Reject(reason) = self.state.policy.on_write(&ctx, &event).await {
            let (accepted, message) = AdmissionOutcome::Rejected(reason).ok_reply();
            return self
                .send_relay(RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                })
                .await;
        }

        let event = Arc::new(event);

        // Ephemeral events are never persisted; reject only if already expired.
        if is_ephemeral(event.kind) {
            if expired(&event, Timestamp::now()) {
                let (accepted, message) = AdmissionOutcome::Expired.ok_reply();
                return self
                    .send_relay(RelayMessage::Ok {
                        event_id,
                        accepted,
                        message,
                    })
                    .await;
            }
            self.state
                .hub
                .write()
                .await
                .broadcast(Arc::clone(&event), self.state.policy.as_ref());
            let (accepted, message) = AdmissionOutcome::Ephemeral.ok_reply();
            return self
                .send_relay(RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                })
                .await;
        }

        // Serialize non-ephemeral check-then-write admission across concurrent peers.
        let _admission = self.state.admission.lock().await;
        let outcome = admit_stored_event(Arc::clone(&self.state.store), Arc::clone(&event)).await;

        if outcome == AdmissionOutcome::Stored {
            self.state
                .hub
                .write()
                .await
                .broadcast(Arc::clone(&event), self.state.policy.as_ref());
        }
        drop(_admission);

        let (accepted, message) = outcome.ok_reply();
        self.send_relay(RelayMessage::Ok {
            event_id,
            accepted,
            message,
        })
        .await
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

        let expected_relay = auth_cfg
            .relay_url
            .as_ref()
            .unwrap_or(&self.state.bound_url);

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

async fn admit_stored_event(store: Arc<dyn EventCache>, event: Arc<Event>) -> AdmissionOutcome {
    let result = tokio::task::spawn_blocking(move || -> Result<AdmissionOutcome, CacheError> {
        let now = Timestamp::now();
        let coordinate = event.coordinate();
        let coord_state = match &coordinate {
            Some(coord) => Some(store.latest(coord)?),
            None => None,
        };
        let exists = if coordinate.is_some() {
            false
        } else {
            !store
                .query(&[FilterSnapshot::new().id(event.id)], None)?
                .is_empty()
        };
        let id_deleted = store.is_deleted(&event.id, &event.pubkey)?;

        if let Err(outcome) =
            check_lifecycle_gate(&event, now, exists, id_deleted, coord_state.as_ref())
        {
            return Ok(outcome);
        }

        let mut replaces = Vec::new();
        if let Some(known) = coord_state.as_ref().and_then(|state| state.latest)
            && supersedes(&event, known)
        {
            replaces.push(known.id);
        }

        let mark_deleted = deletion_targets(&event);
        let deletes = if mark_deleted.is_empty() {
            Vec::new()
        } else {
            resolve_deletions(store.as_ref(), &mark_deleted)?
        };

        let change = EventChange {
            event: Some(EventWithRelays {
                event: Arc::clone(&event),
                relays: BTreeSet::new(),
            }),
            replaces,
            deletes,
            mark_deleted,
            ..Default::default()
        };
        store.write(&change);
        Ok(AdmissionOutcome::Stored)
    })
    .await;

    match result {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(cache_err)) => AdmissionOutcome::StorageError(cache_err.0),
        Err(join_err) => AdmissionOutcome::StorageError(join_err.to_string()),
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
    let (outbound_tx, mut outbound_rx) = mpsc::channel::<OutboundMessage>(state.peer_queue_capacity);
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
