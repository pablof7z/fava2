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
use crate::policy::{
    CommittedEffects, ConnectionContext, ConnectionId, ReadDecision, WriteDecision, WriteEffects,
    can_read_event,
};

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

    async fn eval_on_write(&self, ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        for policy in self.state.policies.iter() {
            if let WriteDecision::Reject(reason) = policy.on_write(ctx, event).await {
                return WriteDecision::Reject(reason);
            }
        }
        WriteDecision::Accept
    }

    async fn eval_on_req(
        &self,
        ctx: &ConnectionContext,
        subscription_id: &str,
        filters: &[FilterSnapshot],
    ) -> ReadDecision {
        for policy in self.state.policies.iter() {
            if let ReadDecision::Close(reason) = policy.on_req(ctx, subscription_id, filters).await
            {
                return ReadDecision::Close(reason);
            }
        }
        ReadDecision::Allow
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
            if let WriteDecision::Reject(reason) = self.eval_on_write(&ctx, &event).await {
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
                .broadcast(Arc::new(event), &self.state.policies);
            return self
                .send_outcome(event_id, AdmissionOutcome::Ephemeral)
                .await;
        }

        // Serialize stored check-then-write admission and post-storage effects across peers.
        let _admission = self.state.admission.lock().await;
        if let WriteDecision::Reject(reason) = self.eval_on_write(&ctx, &event).await {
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

        let mut merged_effects = WriteEffects::default();
        let mut commit_hooks = Vec::new();
        for policy in self.state.policies.iter() {
            match policy.on_stored(&ctx, &event).await {
                Ok(stored) => {
                    let (effects, hook) = stored.into_parts();
                    merged_effects.emit.extend(effects.emit);
                    merged_effects.delete_ids.extend(effects.delete_ids);
                    merged_effects.mark_deleted.extend(effects.mark_deleted);
                    if let Some(hook) = hook {
                        commit_hooks.push(hook);
                    }
                }
                Err(reason) => {
                    drop(commit_hooks);
                    drop(_admission);
                    return self
                        .send_outcome(event_id, AdmissionOutcome::Rejected(reason))
                        .await;
                }
            }
        }

        let committed = match commit_stored_with_effects(
            Arc::clone(&self.state.store),
            trigger_change,
            merged_effects,
        )
        .await
        {
            Ok(batch) => batch,
            Err(outcome) => {
                drop(commit_hooks);
                drop(_admission);
                return self.send_outcome(event_id, outcome).await;
            }
        };

        if !commit_hooks.is_empty() {
            let summary = CommittedEffects {
                trigger: &event,
                trigger_committed: committed.trigger_committed,
                emitted: &committed.emitted,
                delete_ids: &committed.delete_ids,
                mark_deleted: &committed.mark_deleted,
            };
            for hook in commit_hooks {
                hook(&summary);
            }
        }

        {
            let mut hub = self.state.hub.write().await;
            if committed.trigger_committed {
                hub.broadcast(Arc::clone(&event), &self.state.policies);
            }
            for emitted in committed.emitted {
                hub.broadcast(emitted, &self.state.policies);
            }
        }
        drop(_admission);

        self.send_outcome(event_id, AdmissionOutcome::Stored).await
    }

    async fn handle_req(&self, subscription_id: String, filters: Vec<FilterSnapshot>) -> bool {
        let ctx = self.context();
        if let ReadDecision::Close(reason) =
            self.eval_on_req(&ctx, &subscription_id, &filters).await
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
            if !can_read_event(&self.state.policies, &ctx, &record.event) {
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
                        if !can_read_event(&self.state.policies, &ctx, &event) {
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
    live_events: HashMap<EventId, Arc<Event>>,
    deleted_ids: HashSet<EventId>,
    deleted_markers: HashSet<(EventId, PublicKey)>,
}

impl BatchOverlay {
    fn evict_live_event(&mut self, id: &EventId) {
        if let Some(removed) = self.live_events.remove(id)
            && let Some(coord) = removed.coordinate()
            && let Some(state) = self.coordinates.get_mut(&coord)
            && state.latest.is_some_and(|rank| rank.id == *id)
        {
            state.latest = None;
        }
    }

    fn record_change(&mut self, change: &EventChange) {
        if let Some(record) = &change.event {
            let id = record.id();
            self.deleted_ids.remove(&id);
            self.live_events.insert(id, Arc::clone(&record.event));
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
        // Only hard deletions suppress store.latest(coord); tentative `replaces` must not
        // poison store.latest(coord) if the replacing event is later cancelled in-batch.
        for id in &change.replaces {
            self.evict_live_event(id);
        }
        for id in &change.deletes {
            self.evict_live_event(id);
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

fn target_matches_event(targets: &[DeletionTarget], event: &Event) -> bool {
    let coord = event.coordinate();
    targets.iter().any(|target| match target {
        DeletionTarget::Id { id, author } => *id == event.id && *author == event.pubkey,
        DeletionTarget::Coordinate { coordinate, before } => {
            coord.as_ref() == Some(coordinate) && event.created_at <= *before
        }
    })
}

fn resolve_deletions_with_overlay(
    store: &dyn EventCache,
    overlay: &BatchOverlay,
    targets: &[DeletionTarget],
) -> Result<Vec<EventId>, AdmissionOutcome> {
    let mut deletes: BTreeSet<EventId> = resolve_deletions(store, targets)
        .map_err(|err| AdmissionOutcome::StorageError(err.0))?
        .into_iter()
        .collect();
    for target in targets {
        match target {
            DeletionTarget::Id { id, author } => {
                if let Some(ev) = overlay.live_events.get(id)
                    && ev.pubkey == *author
                {
                    deletes.insert(*id);
                }
            }
            DeletionTarget::Coordinate { coordinate, before } => {
                if let Some(current) = overlay
                    .coordinates
                    .get(coordinate)
                    .and_then(|state| state.latest)
                    .filter(|current| current.created_at <= *before)
                {
                    deletes.insert(current.id);
                }
            }
        }
    }
    Ok(deletes.into_iter().collect())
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
            if state
                .latest
                .is_some_and(|known| overlay.deleted_ids.contains(&known.id))
            {
                state.latest = None;
            }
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
    } else if overlay.live_events.contains_key(&event.id) {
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
        resolve_deletions_with_overlay(store, overlay, &mark_deleted)?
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

struct CommittedBatch {
    trigger_committed: bool,
    emitted: Vec<Arc<Event>>,
    delete_ids: Vec<EventId>,
    mark_deleted: Vec<DeletionTarget>,
}

fn prepare_emit_pass(
    store: &dyn EventCache,
    base_trigger_change: &EventChange,
    trigger_id: Option<EventId>,
    trigger_initially_committed: bool,
    candidates: &[Arc<Event>],
    hard_deleted_in_emit: &mut HashSet<EventId>,
) -> Result<(EventChange, bool, Vec<ReadyEmitted>), AdmissionOutcome> {
    let mut pass_trigger_change = base_trigger_change.clone();
    let mut pass_trigger_committed = trigger_initially_committed;
    if let Some(trig_id) = trigger_id
        && hard_deleted_in_emit.contains(&trig_id)
    {
        pass_trigger_committed = false;
        pass_trigger_change.event = None;
        pass_trigger_change.replaces.clear();
    }

    let mut overlay = BatchOverlay::default();
    overlay.record_change(&pass_trigger_change);

    let pass_candidates: Vec<Arc<Event>> = candidates
        .iter()
        .filter(|ev| !hard_deleted_in_emit.contains(&ev.id))
        .cloned()
        .collect();

    let mut coord_groups: HashMap<Coordinate, Vec<usize>> = HashMap::new();
    for (idx, emitted) in pass_candidates.iter().enumerate() {
        if let Some(coord) = emitted.coordinate() {
            coord_groups.entry(coord).or_default().push(idx);
        }
    }
    for indices in coord_groups.values_mut() {
        indices.sort_by(|&a, &b| {
            let rank_a = EventRank::of(&pass_candidates[a]);
            let rank_b = EventRank::of(&pass_candidates[b]);
            if rank_a == rank_b {
                a.cmp(&b)
            } else if rank_a.newer_than(rank_b) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
    }

    let mut processed_coords: HashSet<Coordinate> = HashSet::new();
    let mut seen_ephemeral_ids: HashSet<EventId> = HashSet::new();
    let mut ready: Vec<ReadyEmitted> = Vec::with_capacity(pass_candidates.len());

    for emitted in &pass_candidates {
        if let Some(coord) = emitted.coordinate() {
            if !processed_coords.insert(coord.clone()) {
                continue;
            }
            let Some(indices) = coord_groups.get(&coord) else {
                continue;
            };
            for &cand_idx in indices {
                let cand = &pass_candidates[cand_idx];
                match prepare_stored_event_with_overlay(store, &overlay, cand) {
                    Ok(change) => {
                        hard_deleted_in_emit.extend(change.deletes.iter().copied());
                        overlay.record_change(&change);
                        ready.push(ReadyEmitted::Stored(Arc::clone(cand), change));
                        break;
                    }
                    Err(err @ AdmissionOutcome::StorageError(_)) => return Err(err),
                    Err(AdmissionOutcome::Duplicate | AdmissionOutcome::Superseded) => break,
                    Err(_) => {}
                }
            }
            continue;
        }

        if is_ephemeral(emitted.kind) {
            if !overlay
                .deleted_markers
                .contains(&(emitted.id, emitted.pubkey))
                && seen_ephemeral_ids.insert(emitted.id)
            {
                ready.push(ReadyEmitted::Ephemeral(Arc::clone(emitted)));
            }
            continue;
        }

        match prepare_stored_event_with_overlay(store, &overlay, emitted) {
            Ok(change) => {
                hard_deleted_in_emit.extend(change.deletes.iter().copied());
                overlay.record_change(&change);
                ready.push(ReadyEmitted::Stored(Arc::clone(emitted), change));
            }
            Err(err @ AdmissionOutcome::StorageError(_)) => return Err(err),
            Err(_) => {}
        }
    }

    Ok((pass_trigger_change, pass_trigger_committed, ready))
}

async fn commit_stored_with_effects(
    store: Arc<dyn EventCache>,
    mut trigger_change: EventChange,
    effects: WriteEffects,
) -> Result<CommittedBatch, AdmissionOutcome> {
    let result =
        tokio::task::spawn_blocking(move || -> Result<CommittedBatch, AdmissionOutcome> {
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

            let trigger_id = trigger_change.event.as_ref().map(EventWithRelays::id);
            let mut trigger_initially_committed = trigger_change.event.is_some();
            if let Some(record) = &trigger_change.event {
                let deleted_by_effect = trigger_change.deletes.contains(&record.id())
                    || target_matches_event(&trigger_change.mark_deleted, &record.event);
                if deleted_by_effect {
                    trigger_initially_committed = false;
                    if !trigger_change.deletes.contains(&record.id()) {
                        trigger_change.deletes.push(record.id());
                    }
                    trigger_change.event = None;
                    trigger_change.replaces.clear();
                }
            }

            let now = Timestamp::now();
            let mut base_overlay = BatchOverlay::default();
            base_overlay.record_change(&trigger_change);
            let candidates: Vec<Arc<Event>> = emit
                .into_iter()
                .filter(|emitted| {
                    emitted.kind != KIND_AUTH
                        && verify_event(emitted, VerifyTrust::Untrusted).is_ok()
                        && !expired(emitted, now)
                        && !base_overlay.deleted_ids.contains(&emitted.id)
                        && !base_overlay
                            .deleted_markers
                            .contains(&(emitted.id, emitted.pubkey))
                })
                .map(Arc::new)
                .collect();

            let mut hard_deleted_in_emit: HashSet<EventId> = HashSet::new();
            let (trigger_change, trigger_committed, ready) = loop {
                let (pass_trigger_change, pass_trigger_committed, ready) = prepare_emit_pass(
                    store.as_ref(),
                    &trigger_change,
                    trigger_id,
                    trigger_initially_committed,
                    &candidates,
                    &mut hard_deleted_in_emit,
                )?;
                let cancelled_trigger = pass_trigger_committed
                    && trigger_id.is_some_and(|id| hard_deleted_in_emit.contains(&id));
                let cancelled_stored = ready.iter().any(|item| match item {
                    ReadyEmitted::Stored(ev, _) => hard_deleted_in_emit.contains(&ev.id),
                    ReadyEmitted::Ephemeral(_) => false,
                });
                if !cancelled_trigger && !cancelled_stored {
                    break (pass_trigger_change, pass_trigger_committed, ready);
                }
            };

            let mut committed_deletes: BTreeSet<EventId> =
                trigger_change.deletes.iter().copied().collect();
            let mut committed_mark_deleted: BTreeSet<DeletionTarget> =
                trigger_change.mark_deleted.iter().cloned().collect();

            let mut changes = Vec::with_capacity(1 + ready.len());
            if trigger_change.event.is_some()
                || !trigger_change.deletes.is_empty()
                || !trigger_change.replaces.is_empty()
                || !trigger_change.mark_deleted.is_empty()
            {
                changes.push(trigger_change);
            }

            let mut to_broadcast = Vec::with_capacity(ready.len());
            for item in ready {
                match item {
                    ReadyEmitted::Ephemeral(ev) => {
                        if !hard_deleted_in_emit.contains(&ev.id) {
                            to_broadcast.push(ev);
                        }
                    }
                    ReadyEmitted::Stored(ev, change) => {
                        committed_deletes.extend(change.deletes.iter().copied());
                        committed_mark_deleted.extend(change.mark_deleted.iter().cloned());
                        changes.push(change);
                        to_broadcast.push(ev);
                    }
                }
            }
            store.write(&changes);
            Ok(CommittedBatch {
                trigger_committed,
                emitted: to_broadcast,
                delete_ids: committed_deletes.into_iter().collect(),
                mark_deleted: committed_mark_deleted.into_iter().collect(),
            })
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
    use crate::{RelayInfo, RelayPolicy, RelayServer, StoredEffects};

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
        ) -> Result<StoredEffects, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if event.content == "trigger" {
                Ok(StoredEffects::new(WriteEffects {
                    emit: self.emitted.clone(),
                    ..Default::default()
                }))
            } else {
                Ok(StoredEffects::default())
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
        store.write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(existing.clone()),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }]);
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
        store.write(&[EventChange {
            mark_deleted: vec![DeletionTarget::Id {
                id: victim.id,
                author: victim.pubkey,
            }],
            ..Default::default()
        }]);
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
        writes: Arc<StdMutex<Vec<Vec<EventChange>>>>,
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

        fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
            self.writes.lock().unwrap().push(changes.to_vec());
            self.inner.write(changes).map_err(|never| match never {})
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
        ) -> Result<StoredEffects, String> {
            self.on_stored_ran.store(true, Ordering::SeqCst);
            if let Some(flag) = &self.fail_read_flag {
                flag.store(true, Ordering::SeqCst);
            }
            if event.content == "trigger" {
                Ok(StoredEffects::new(self.effects.clone()))
            } else {
                Ok(StoredEffects::default())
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
            store.write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(victim.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }]);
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
        let [change] = recorded[0].as_slice() else {
            panic!("expected one change for the trigger and its deletions");
        };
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
        store.write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(existing.clone()),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }]);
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

    async fn send_event_wait_ok(
        ws: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        event: &Event,
    ) -> (bool, String) {
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Event(event.clone()))
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected OK");
            };
            if let Some(RelayMessage::Ok {
                event_id,
                accepted,
                message,
            }) = decode_relay_message(txt.as_str()).unwrap()
                && event_id == event.id
            {
                return (accepted, message);
            }
        }
    }

    async fn subscribe_until_eose(
        ws: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        sub_id: &str,
        filters: Vec<FilterSnapshot>,
    ) -> Vec<EventId> {
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Req {
                subscription_id: sub_id.to_owned(),
                filters,
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
        let mut ids = Vec::new();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected EOSE");
            };
            match decode_relay_message(txt.as_str()).unwrap() {
                Some(RelayMessage::Event {
                    subscription_id,
                    event,
                }) if subscription_id == sub_id => ids.push(event.id),
                Some(RelayMessage::Eose { subscription_id }) if subscription_id == sub_id => {
                    return ids;
                }
                _ => {}
            }
        }
    }

    #[tokio::test]
    async fn multi_policy_stack_order_short_circuit_merge_and_builder_store() {
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let relay = TestAccount::new("relay");
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));

        let builder = RelayServer::builder(Arc::clone(&store));
        assert!(Arc::ptr_eq(&builder.store(), &store));

        let log = Arc::new(StdMutex::new(Vec::<&'static str>::new()));

        struct RecordingPolicy {
            name: &'static str,
            nips: &'static [u16],
            reject_author: Option<PublicKey>,
            close_kind: Option<u16>,
            hide_kind: Option<u16>,
            emit_event: Option<Event>,
            delete_id: Option<EventId>,
            mark_target: Option<DeletionTarget>,
            log: Arc<StdMutex<Vec<&'static str>>>,
        }

        #[async_trait::async_trait]
        impl RelayPolicy for RecordingPolicy {
            async fn on_write(&self, _ctx: &ConnectionContext, event: &Event) -> WriteDecision {
                self.log.lock().unwrap().push(self.name);
                if self.reject_author == Some(event.pubkey) {
                    WriteDecision::Reject(format!("restricted: rejected by {}", self.name))
                } else {
                    WriteDecision::Accept
                }
            }

            async fn on_stored(
                &self,
                _ctx: &ConnectionContext,
                event: &Event,
            ) -> Result<StoredEffects, String> {
                if event.content != "trigger" {
                    return Ok(StoredEffects::default());
                }
                Ok(StoredEffects::new(WriteEffects {
                    emit: self.emit_event.iter().cloned().collect(),
                    delete_ids: self.delete_id.into_iter().collect(),
                    mark_deleted: self.mark_target.iter().cloned().collect(),
                }))
            }

            async fn on_req(
                &self,
                _ctx: &ConnectionContext,
                _sub_id: &str,
                filters: &[FilterSnapshot],
            ) -> ReadDecision {
                self.log.lock().unwrap().push(self.name);
                let blocked = self.close_kind.is_some_and(|k| {
                    filters
                        .iter()
                        .any(|f| f.kinds.as_ref().is_some_and(|ks| ks.contains(&k)))
                });
                if blocked {
                    ReadDecision::Close(format!("restricted: closed by {}", self.name))
                } else {
                    ReadDecision::Allow
                }
            }

            fn can_read_event(&self, _ctx: &ConnectionContext, event: &Event) -> bool {
                self.hide_kind != Some(event.kind)
            }

            fn supported_nips(&self) -> &[u16] {
                self.nips
            }
        }

        let victim1 = signed(&alice, KIND_TEXT_NOTE, "victim1", 10, vec![]).await;
        let victim2 = signed(&alice, KIND_TEXT_NOTE, "victim2", 11, vec![]).await;
        for ev in [&victim1, &victim2] {
            store.write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(ev.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }]);
        }
        store.flush();

        let emitted1 = signed(&relay, KIND_TEXT_NOTE, "emitted-1", 20, vec![]).await;
        let emitted2 = signed(&relay, KIND_TEXT_NOTE, "emitted-2", 21, vec![]).await;

        let handle = builder
            .info(RelayInfo {
                name: Some("Stacked".into()),
                supported_nips: Vec::new(),
                ..Default::default()
            })
            .policy(RecordingPolicy {
                name: "p1",
                nips: &[29, 50],
                reject_author: Some(bob.public_key()),
                close_kind: Some(4),
                hide_kind: Some(1059),
                emit_event: Some(emitted1.clone()),
                delete_id: Some(victim1.id),
                mark_target: None,
                log: Arc::clone(&log),
            })
            .policy(RecordingPolicy {
                name: "p2",
                nips: &[77, 29],
                reject_author: None,
                close_kind: Some(9),
                hide_kind: Some(1060),
                emit_event: Some(emitted2.clone()),
                delete_id: Some(victim2.id),
                mark_target: Some(DeletionTarget::Id {
                    id: victim2.id,
                    author: victim2.pubkey,
                }),
                log: Arc::clone(&log),
            })
            .build()
            .bind("127.0.0.1:0")
            .await
            .unwrap();

        // Check unioned supported_nips in NIP-11.
        let http_url = format!("http://{}/", handle.local_addr());
        let nip11_text = reqwest::Client::new()
            .get(&http_url)
            .header(reqwest::header::ACCEPT, "application/nostr+json")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let nip11: serde_json::Value = serde_json::from_str(&nip11_text).unwrap();
        assert_eq!(
            nip11["supported_nips"],
            serde_json::json!([1, 9, 11, 29, 40, 50, 77])
        );

        let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();

        // on_write short-circuit: p1 rejects bob without calling p2 (for both ephemeral and stored).
        log.lock().unwrap().clear();
        let bob_ephem = signed(
            &bob,
            20_001,
            "bob-ephem",
            Timestamp::now().as_secs(),
            vec![],
        )
        .await;
        let (ok, msg) = send_event_wait_ok(&mut ws, &bob_ephem).await;
        assert!(!ok);
        assert_eq!(msg, "restricted: rejected by p1");
        assert_eq!(*log.lock().unwrap(), vec!["p1"]);

        log.lock().unwrap().clear();
        let bob_stored = signed(&bob, KIND_TEXT_NOTE, "bob-stored", 30, vec![]).await;
        let (ok, msg) = send_event_wait_ok(&mut ws, &bob_stored).await;
        assert!(!ok);
        assert_eq!(msg, "restricted: rejected by p1");
        assert_eq!(*log.lock().unwrap(), vec!["p1"]);

        // on_req short-circuit: p1 closes kind 4 without calling p2; kind 9 closes via p2.
        log.lock().unwrap().clear();
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Req {
                subscription_id: "s-k4".into(),
                filters: vec![FilterSnapshot::new().kind(4)],
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected CLOSED");
            };
            if let Some(RelayMessage::Closed {
                subscription_id,
                message,
            }) = decode_relay_message(txt.as_str()).unwrap()
                && subscription_id == "s-k4"
            {
                assert_eq!(message, "restricted: closed by p1");
                break;
            }
        }
        assert_eq!(*log.lock().unwrap(), vec!["p1"]);

        log.lock().unwrap().clear();
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Req {
                subscription_id: "s-k9".into(),
                filters: vec![FilterSnapshot::new().kind(9)],
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected CLOSED");
            };
            if let Some(RelayMessage::Closed {
                subscription_id,
                message,
            }) = decode_relay_message(txt.as_str()).unwrap()
                && subscription_id == "s-k9"
            {
                assert_eq!(message, "restricted: closed by p2");
                break;
            }
        }
        assert_eq!(*log.lock().unwrap(), vec!["p1", "p2"]);

        // can_read_event across p1 (1059) and p2 (1060) on both backfill and live.
        let hidden_p1 = signed(&alice, 1059, "h1", 15, vec![]).await;
        let hidden_p2 = signed(&alice, 1060, "h2", 16, vec![]).await;
        for ev in [&hidden_p1, &hidden_p2] {
            let (ok, _) = send_event_wait_ok(&mut ws, ev).await;
            assert!(ok);
        }

        let backfill = subscribe_until_eose(&mut ws, "all", vec![FilterSnapshot::new()]).await;
        assert!(!backfill.contains(&hidden_p1.id));
        assert!(!backfill.contains(&hidden_p2.id));
        assert!(backfill.contains(&victim1.id));
        assert!(backfill.contains(&victim2.id));

        // Merged WriteEffects from p1 + p2 + live hidden event filtering.
        let hidden_p2_live = signed(&alice, 1060, "h2-live", 22, vec![]).await;
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Event(hidden_p2_live.clone()))
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();
        let trigger = signed(&alice, KIND_TEXT_NOTE, "trigger", 25, vec![]).await;
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Event(trigger.clone()))
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();

        let mut live_ids = Vec::new();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected OK");
            };
            match decode_relay_message(txt.as_str()).unwrap() {
                Some(RelayMessage::Event { event, .. }) => live_ids.push(event.id),
                Some(RelayMessage::Ok {
                    event_id,
                    accepted: true,
                    ..
                }) if event_id == trigger.id => break,
                _ => {}
            }
        }
        assert_eq!(live_ids, vec![trigger.id, emitted1.id, emitted2.id]);
        assert!(!live_ids.contains(&hidden_p2_live.id));

        store.flush();
        assert!(
            store
                .query(&[FilterSnapshot::new().ids([victim1.id, victim2.id])], None)
                .unwrap()
                .is_empty()
        );
        assert!(!store.is_deleted(&victim1.id, &victim1.pubkey).unwrap());
        assert!(store.is_deleted(&victim2.id, &victim2.pubkey).unwrap());
        assert_eq!(
            store
                .query(
                    &[FilterSnapshot::new().ids([trigger.id, emitted1.id, emitted2.id])],
                    None
                )
                .unwrap()
                .len(),
            3
        );

        drop(ws);
        handle.shutdown().await;
    }

    #[tokio::test]
    async fn on_commit_runs_after_commit_before_broadcast_and_drops_on_abort() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");

        // Part A: successful commit runs hooks in registration order BEFORE broadcast and passes
        // only actually admitted emitted events.
        {
            let backend = MemoryStoreBackend::unbounded();
            let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
            let visible = Arc::new(RwLock::new(HashSet::<EventId>::new()));
            let hook_order = Arc::new(StdMutex::new(Vec::<&'static str>::new()));
            let admitted_seen = Arc::new(StdMutex::new(Vec::<EventId>::new()));

            let admitted_emit = signed(&relay, KIND_TEXT_NOTE, "admitted", 101, vec![]).await;
            let mut unsigned_emit = signed(&relay, KIND_TEXT_NOTE, "unsigned", 102, vec![]).await;
            unsigned_emit.sig = None;
            let victim = signed(&alice, KIND_TEXT_NOTE, "victim", 100, vec![]).await;
            store.write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(victim.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }]);
            store.flush();

            struct FirstCommitPolicy {
                visible: Arc<RwLock<HashSet<EventId>>>,
                hook_order: Arc<StdMutex<Vec<&'static str>>>,
                admitted_seen: Arc<StdMutex<Vec<EventId>>>,
                emit: Vec<Event>,
                delete_id: EventId,
                target: DeletionTarget,
            }

            #[async_trait::async_trait]
            impl RelayPolicy for FirstCommitPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    let visible = Arc::clone(&self.visible);
                    let hook_order = Arc::clone(&self.hook_order);
                    let admitted_seen = Arc::clone(&self.admitted_seen);
                    let expected_delete = self.delete_id;
                    let expected_target = self.target.clone();
                    Ok(StoredEffects::new(WriteEffects {
                        emit: self.emit.clone(),
                        delete_ids: vec![self.delete_id],
                        mark_deleted: vec![self.target.clone()],
                    })
                    .on_commit(move |committed| {
                        hook_order.lock().unwrap().push("p1");
                        // Make trigger + emitted visible ONLY inside on_commit; if broadcast ran
                        // before on_commit, watcher would miss them!
                        let mut guard = visible.write().unwrap();
                        guard.insert(committed.trigger.id);
                        for ev in committed.emitted {
                            guard.insert(ev.id);
                        }
                        *admitted_seen.lock().unwrap() =
                            committed.emitted.iter().map(|e| e.id).collect();
                        assert!(committed.delete_ids.contains(&expected_delete));
                        assert!(committed.mark_deleted.contains(&expected_target));
                    }))
                }

                fn can_read_event(&self, _ctx: &ConnectionContext, event: &Event) -> bool {
                    self.visible.read().unwrap().contains(&event.id)
                }
            }

            struct SecondCommitPolicy {
                hook_order: Arc<StdMutex<Vec<&'static str>>>,
            }

            #[async_trait::async_trait]
            impl RelayPolicy for SecondCommitPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    let hook_order = Arc::clone(&self.hook_order);
                    Ok(StoredEffects::default().on_commit(move |_| {
                        hook_order.lock().unwrap().push("p2");
                    }))
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(FirstCommitPolicy {
                    visible: Arc::clone(&visible),
                    hook_order: Arc::clone(&hook_order),
                    admitted_seen: Arc::clone(&admitted_seen),
                    emit: vec![admitted_emit.clone(), unsigned_emit],
                    delete_id: victim.id,
                    target: DeletionTarget::Id {
                        id: victim.id,
                        author: victim.pubkey,
                    },
                })
                .policy(SecondCommitPolicy {
                    hook_order: Arc::clone(&hook_order),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            subscribe_until_eose(&mut ws, "watch", vec![FilterSnapshot::new()]).await;

            let trigger = signed(&alice, KIND_TEXT_NOTE, "go", 103, vec![]).await;
            ws.send(Message::Text(
                encode_client_message(&ClientMessage::Event(trigger.clone()))
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();

            let mut received = Vec::new();
            loop {
                let Some(Ok(Message::Text(txt))) = ws.next().await else {
                    panic!("expected OK");
                };
                match decode_relay_message(txt.as_str()).unwrap() {
                    Some(RelayMessage::Event { event, .. }) => received.push(event.id),
                    Some(RelayMessage::Ok {
                        event_id,
                        accepted: true,
                        ..
                    }) if event_id == trigger.id => break,
                    _ => {}
                }
            }
            assert_eq!(received, vec![trigger.id, admitted_emit.id]);
            assert_eq!(*hook_order.lock().unwrap(), vec!["p1", "p2"]);
            assert_eq!(*admitted_seen.lock().unwrap(), vec![admitted_emit.id]);

            drop(ws);
            handle.shutdown().await;
        }

        // Part B: later policy returns Err -> earlier policy's on_commit is dropped without running.
        {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let ran = Arc::new(AtomicBool::new(false));

            struct OkWithHook {
                ran: Arc<AtomicBool>,
                emit: Event,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for OkWithHook {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    let ran = Arc::clone(&self.ran);
                    Ok(StoredEffects::new(WriteEffects {
                        emit: vec![self.emit.clone()],
                        ..Default::default()
                    })
                    .on_commit(move |_| {
                        ran.store(true, Ordering::SeqCst);
                    }))
                }
            }
            struct AbortPolicy;
            #[async_trait::async_trait]
            impl RelayPolicy for AbortPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    Err("restricted: aborted by p2".into())
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(OkWithHook {
                    ran: Arc::clone(&ran),
                    emit: signed(&relay, KIND_TEXT_NOTE, "never", 200, vec![]).await,
                })
                .policy(AbortPolicy)
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            let trigger = signed(&alice, KIND_TEXT_NOTE, "abort", 201, vec![]).await;
            let (accepted, message) = send_event_wait_ok(&mut ws, &trigger).await;
            assert!(!accepted);
            assert_eq!(message, "restricted: aborted by p2");
            assert!(!ran.load(Ordering::SeqCst));
            store.flush();
            assert_eq!(store.count().unwrap(), 0);

            drop(ws);
            handle.shutdown().await;
        }

        // Part C: commit_stored_with_effects hits StorageError -> on_commit is dropped without running.
        {
            let backend = RecordingFaultBackend::new();
            let fail_latest_kind = Arc::clone(&backend.fail_latest_kind);
            let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
            let ran = Arc::new(AtomicBool::new(false));

            struct FaultCommitPolicy {
                ran: Arc<AtomicBool>,
                emit: Event,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for FaultCommitPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    let ran = Arc::clone(&self.ran);
                    Ok(StoredEffects::new(WriteEffects {
                        emit: vec![self.emit.clone()],
                        ..Default::default()
                    })
                    .on_commit(move |_| {
                        ran.store(true, Ordering::SeqCst);
                    }))
                }
            }

            let emit_addr = signed(&relay, 30_000, "state", 300, vec![Tag::identifier("g")]).await;
            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(FaultCommitPolicy {
                    ran: Arc::clone(&ran),
                    emit: emit_addr,
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            *fail_latest_kind.lock().unwrap() = Some(30_000);
            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            let trigger = signed(&alice, KIND_TEXT_NOTE, "fault", 301, vec![]).await;
            let (accepted, message) = send_event_wait_ok(&mut ws, &trigger).await;
            assert!(!accepted);
            assert!(message.starts_with("error:"));
            assert!(!ran.load(Ordering::SeqCst));
            store.flush();
            assert_eq!(store.count().unwrap(), 0);

            drop(ws);
            handle.shutdown().await;
        }
    }

    #[tokio::test]
    async fn batch_overlay_order_independent_coordinate_coalescing() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");
        let v_older = signed(&relay, 30_000, "v1", 100, vec![Tag::identifier("room")]).await;
        let v_newer = signed(&relay, 30_000, "v2", 200, vec![Tag::identifier("room")]).await;

        struct EmitOne {
            ev: Event,
            committed_emitted: Arc<StdMutex<Vec<EventId>>>,
        }
        #[async_trait::async_trait]
        impl RelayPolicy for EmitOne {
            async fn on_stored(
                &self,
                _ctx: &ConnectionContext,
                _event: &Event,
            ) -> Result<StoredEffects, String> {
                let committed_emitted = Arc::clone(&self.committed_emitted);
                Ok(StoredEffects::new(WriteEffects {
                    emit: vec![self.ev.clone()],
                    ..Default::default()
                })
                .on_commit(move |c| {
                    *committed_emitted.lock().unwrap() = c.emitted.iter().map(|e| e.id).collect();
                }))
            }
        }

        for (first, second) in [(&v_older, &v_newer), (&v_newer, &v_older)] {
            let backend = RecordingFaultBackend::new();
            let writes = Arc::clone(&backend.writes);
            let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
            let seen_a = Arc::new(StdMutex::new(Vec::new()));
            let seen_b = Arc::new(StdMutex::new(Vec::new()));

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(EmitOne {
                    ev: first.clone(),
                    committed_emitted: Arc::clone(&seen_a),
                })
                .policy(EmitOne {
                    ev: second.clone(),
                    committed_emitted: Arc::clone(&seen_b),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            subscribe_until_eose(&mut ws, "sub", vec![FilterSnapshot::new()]).await;

            let trigger = signed(&alice, KIND_TEXT_NOTE, "coalesce", 300, vec![]).await;
            ws.send(Message::Text(
                encode_client_message(&ClientMessage::Event(trigger.clone()))
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();

            let mut broadcast_ids = Vec::new();
            loop {
                let Some(Ok(Message::Text(txt))) = ws.next().await else {
                    panic!("expected OK");
                };
                match decode_relay_message(txt.as_str()).unwrap() {
                    Some(RelayMessage::Event { event, .. }) => broadcast_ids.push(event.id),
                    Some(RelayMessage::Ok {
                        event_id,
                        accepted: true,
                        ..
                    }) if event_id == trigger.id => break,
                    _ => {}
                }
            }

            assert_eq!(broadcast_ids, vec![trigger.id, v_newer.id]);
            assert_eq!(*seen_a.lock().unwrap(), vec![v_newer.id]);
            assert_eq!(*seen_b.lock().unwrap(), vec![v_newer.id]);

            drop(ws);
            handle.shutdown().await;

            // Only trigger + winning v_newer were written; superseded v_older was never written.
            let recorded = writes.lock().unwrap();
            assert_eq!(
                recorded.len(),
                1,
                "trigger and winner must be written together"
            );
            let written_ids: Vec<EventId> = recorded[0]
                .iter()
                .filter_map(|c| c.event.as_ref().map(EventWithRelays::id))
                .collect();
            assert_eq!(written_ids, vec![trigger.id, v_newer.id]);
            assert_eq!(
                store
                    .latest(&v_newer.coordinate().unwrap())
                    .unwrap()
                    .latest
                    .map(|r| r.id),
                Some(v_newer.id)
            );
        }
    }

    #[tokio::test]
    async fn batch_overlay_suppresses_deleted_latest_resolves_nip09_and_prevents_resurrection() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");

        // 1. store.latest is suppressed when deleted in overlay, allowing an older coordinate version.
        {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let existing_v2 =
                signed(&relay, 30_000, "v2", 200, vec![Tag::identifier("room")]).await;
            let replacement_v1 =
                signed(&relay, 30_000, "v1", 100, vec![Tag::identifier("room")]).await;
            let coord = existing_v2.coordinate().unwrap();
            store.write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(existing_v2.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }]);
            store.flush();

            struct ReplaceDeletedWithOlder {
                delete_id: EventId,
                emit: Event,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for ReplaceDeletedWithOlder {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    Ok(StoredEffects::new(WriteEffects {
                        emit: vec![self.emit.clone()],
                        delete_ids: vec![self.delete_id],
                        ..Default::default()
                    }))
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(ReplaceDeletedWithOlder {
                    delete_id: existing_v2.id,
                    emit: replacement_v1.clone(),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            let trigger = signed(&alice, KIND_TEXT_NOTE, "swap", 300, vec![]).await;
            let (ok, _) = send_event_wait_ok(&mut ws, &trigger).await;
            assert!(ok);
            drop(ws);
            handle.shutdown().await;

            assert_eq!(
                store.latest(&coord).unwrap().latest.map(|r| r.id),
                Some(replacement_v1.id)
            );
            assert!(
                store
                    .query(&[FilterSnapshot::new().id(existing_v2.id)], None)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                store
                    .query(&[FilterSnapshot::new().id(replacement_v1.id)], None)
                    .unwrap()
                    .len(),
                1
            );
        }

        // 2. NIP-09 deletion inside effects.emit resolves against overlay.live_events.
        {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let intra_note = signed(&relay, KIND_TEXT_NOTE, "ephemeralized", 100, vec![]).await;
            let intra_del = signed(
                &relay,
                fava_primitives::KIND_EVENT_DELETION,
                "del",
                101,
                vec![Tag::event(intra_note.id)],
            )
            .await;

            struct IntraBatchNip09 {
                emit: Vec<Event>,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for IntraBatchNip09 {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    Ok(StoredEffects::new(WriteEffects {
                        emit: self.emit.clone(),
                        ..Default::default()
                    }))
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(IntraBatchNip09 {
                    emit: vec![intra_note.clone(), intra_del.clone()],
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            subscribe_until_eose(&mut ws, "watch", vec![FilterSnapshot::new()]).await;

            let trigger = signed(&alice, KIND_TEXT_NOTE, "t", 102, vec![]).await;
            ws.send(Message::Text(
                encode_client_message(&ClientMessage::Event(trigger.clone()))
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();
            let mut broadcast_ids = Vec::new();
            loop {
                let Some(Ok(Message::Text(txt))) = ws.next().await else {
                    panic!("expected OK");
                };
                match decode_relay_message(txt.as_str()).unwrap() {
                    Some(RelayMessage::Event { event, .. }) => broadcast_ids.push(event.id),
                    Some(RelayMessage::Ok {
                        event_id,
                        accepted: true,
                        ..
                    }) if event_id == trigger.id => break,
                    _ => {}
                }
            }
            assert_eq!(broadcast_ids, vec![trigger.id, intra_del.id]);

            drop(ws);
            handle.shutdown().await;

            assert!(
                store
                    .query(&[FilterSnapshot::new().id(intra_note.id)], None)
                    .unwrap()
                    .is_empty()
            );
            assert!(
                store
                    .is_deleted(&intra_note.id, &intra_note.pubkey)
                    .unwrap()
            );
        }

        // 3. Emitted ID or trigger ID in delete_ids cannot resurrect or leave dangling coordinate pointers.
        {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let emitted_addr = signed(
                &relay,
                30_000,
                "emit-addr",
                100,
                vec![Tag::identifier("e-room")],
            )
            .await;
            let emitted_coord = emitted_addr.coordinate().unwrap();
            let trigger_addr = signed(
                &alice,
                30_000,
                "trig-addr",
                101,
                vec![Tag::identifier("t-room")],
            )
            .await;
            let trigger_coord = trigger_addr.coordinate().unwrap();

            struct SelfDeletingPolicy {
                emitted_addr: Event,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for SelfDeletingPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    event: &Event,
                ) -> Result<StoredEffects, String> {
                    if event.content == "trig-addr" {
                        Ok(StoredEffects::new(WriteEffects {
                            emit: vec![self.emitted_addr.clone()],
                            delete_ids: vec![event.id, self.emitted_addr.id],
                            ..Default::default()
                        }))
                    } else {
                        Ok(StoredEffects::default())
                    }
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(SelfDeletingPolicy {
                    emitted_addr: emitted_addr.clone(),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            let (ok, _) = send_event_wait_ok(&mut ws, &trigger_addr).await;
            assert!(ok);

            store.flush();
            assert_eq!(store.count().unwrap(), 0);
            assert_eq!(store.latest(&emitted_coord).unwrap().latest, None);
            assert_eq!(store.latest(&trigger_coord).unwrap().latest, None);

            // Re-submitting emitted_addr and trigger coordinate must succeed cleanly, not fail
            // with Duplicate/Superseded from a dangling coordinate pointer!
            let (ok_emitted, msg_emitted) = send_event_wait_ok(&mut ws, &emitted_addr).await;
            assert!(
                ok_emitted,
                "unexpected rejection for emitted_addr: {msg_emitted}"
            );
            assert_eq!(msg_emitted, "");

            let resubmitted = signed(
                &alice,
                30_000,
                "older-ok",
                50,
                vec![Tag::identifier("t-room")],
            )
            .await;
            let (ok_trig, msg_trig) = send_event_wait_ok(&mut ws, &resubmitted).await;
            assert!(ok_trig, "unexpected rejection for resubmitted: {msg_trig}");
            assert_eq!(msg_trig, "");

            drop(ws);
            handle.shutdown().await;
        }
    }

    #[tokio::test]
    async fn batch_overlay_cancelled_tentative_replaces_prevents_duplicate_coordinates() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");

        // Repro 1A-i: trigger replaces `existing` (t=100), intra-batch kind 5 cancels `trigger`,
        // and an older candidate (t=50) must see `existing` (not suppressed by tentative `replaces`)
        // so `store` keeps only `existing` with zero duplicate coordinate rows.
        {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let existing =
                signed(&alice, 30_000, "existing", 100, vec![Tag::identifier("r")]).await;
            let coord = existing.coordinate().unwrap();
            store.write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(existing.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }]);
            store.flush();

            let trigger = signed(&alice, 30_000, "trig-v2", 200, vec![Tag::identifier("r")]).await;
            let del_trigger = signed(
                &alice,
                fava_primitives::KIND_EVENT_DELETION,
                "del-trig",
                250,
                vec![Tag::event(trigger.id)],
            )
            .await;
            let stale_emit =
                signed(&alice, 30_000, "stale-v0", 50, vec![Tag::identifier("r")]).await;
            let seen_trigger_committed = Arc::new(StdMutex::new(None::<bool>));

            struct Repro1APolicy {
                emit: Vec<Event>,
                seen_trigger_committed: Arc<StdMutex<Option<bool>>>,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for Repro1APolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    let seen = Arc::clone(&self.seen_trigger_committed);
                    Ok(StoredEffects::new(WriteEffects {
                        emit: self.emit.clone(),
                        ..Default::default()
                    })
                    .on_commit(move |c| {
                        *seen.lock().unwrap() = Some(c.trigger_committed);
                    }))
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(Repro1APolicy {
                    emit: vec![del_trigger.clone(), stale_emit.clone()],
                    seen_trigger_committed: Arc::clone(&seen_trigger_committed),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            let (ok, msg) = send_event_wait_ok(&mut ws, &trigger).await;
            assert!(ok, "unexpected failure: {msg}");
            drop(ws);
            handle.shutdown().await;

            assert_eq!(*seen_trigger_committed.lock().unwrap(), Some(false));
            let rows = store
                .query(&[FilterSnapshot::new().kind(30_000).identifier("r")], None)
                .unwrap();
            assert_eq!(rows.len(), 1, "must not leave duplicate coordinate rows");
            assert_eq!(rows[0].id(), existing.id);
            assert_eq!(
                store.latest(&coord).unwrap().latest.map(|r| r.id),
                Some(existing.id)
            );
        }

        // Repro 1A-ii: emitted `newer` (t=200) tentatively replaces `existing` (t=100), then
        // `del_newer` cancels `newer`; `stale` (t=50) must be superseded by `existing`, while
        // `middle` (t=150) cleanly replaces `existing`.
        for (candidate, expected_winner) in [
            (
                signed(&relay, 30_000, "stale", 50, vec![Tag::identifier("r2")]).await,
                "existing",
            ),
            (
                signed(&relay, 30_000, "middle", 150, vec![Tag::identifier("r2")]).await,
                "middle",
            ),
        ] {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let existing =
                signed(&relay, 30_000, "existing", 100, vec![Tag::identifier("r2")]).await;
            let coord = existing.coordinate().unwrap();
            store.write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(existing.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }]);
            store.flush();

            let newer = signed(&relay, 30_000, "newer", 200, vec![Tag::identifier("r2")]).await;
            let del_newer = signed(
                &relay,
                fava_primitives::KIND_EVENT_DELETION,
                "del-newer",
                250,
                vec![Tag::event(newer.id)],
            )
            .await;

            struct Repro1AEmitPolicy {
                emit: Vec<Event>,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for Repro1AEmitPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    event: &Event,
                ) -> Result<StoredEffects, String> {
                    if event.content == "go" {
                        Ok(StoredEffects::new(WriteEffects {
                            emit: self.emit.clone(),
                            ..Default::default()
                        }))
                    } else {
                        Ok(StoredEffects::default())
                    }
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(Repro1AEmitPolicy {
                    emit: vec![newer, del_newer, candidate.clone()],
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            let trigger = signed(&alice, KIND_TEXT_NOTE, "go", 300, vec![]).await;
            let (ok, _) = send_event_wait_ok(&mut ws, &trigger).await;
            assert!(ok);
            drop(ws);
            handle.shutdown().await;

            let expected_id = if expected_winner == "existing" {
                existing.id
            } else {
                candidate.id
            };
            let rows = store
                .query(&[FilterSnapshot::new().kind(30_000).identifier("r2")], None)
                .unwrap();
            assert_eq!(rows.len(), 1, "must not leave duplicate coordinate rows");
            assert_eq!(rows[0].id(), expected_id);
            assert_eq!(
                store.latest(&coord).unwrap().latest.map(|r| r.id),
                Some(expected_id)
            );
        }
    }

    #[tokio::test]
    async fn batch_overlay_fixed_point_cancels_superseded_trigger_deleted_in_emit() {
        let alice = TestAccount::new("alice");

        // Repro 1B: `trigger` (t=100) is superseded by `newer` (t=200) in `emit`, and an
        // intra-batch kind 5 (`del_coord` via `a`-tag, or `del_both` via `e`-tags) deletes the
        // coordinate / both. Fixed-point re-prepare must cancel `trigger` so it is never stored,
        // never broadcast, and reports `trigger_committed == false`.
        for use_coord_tag in [true, false] {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let trigger = signed(
                &alice,
                30_000,
                "trig-v1",
                100,
                vec![Tag::identifier("room")],
            )
            .await;
            let coord = trigger.coordinate().unwrap();
            let newer = signed(
                &alice,
                30_000,
                "emit-v2",
                200,
                vec![Tag::identifier("room")],
            )
            .await;
            let del = if use_coord_tag {
                signed(
                    &alice,
                    fava_primitives::KIND_EVENT_DELETION,
                    "del-coord",
                    250,
                    vec![Tag::coordinate(&coord, None)],
                )
                .await
            } else {
                signed(
                    &alice,
                    fava_primitives::KIND_EVENT_DELETION,
                    "del-both",
                    250,
                    vec![Tag::event(newer.id), Tag::event(trigger.id)],
                )
                .await
            };

            type SeenCommit = Arc<StdMutex<Option<(bool, Vec<EventId>)>>>;
            let seen_commit: SeenCommit = Arc::new(StdMutex::new(None));

            struct Repro1BPolicy {
                emit: Vec<Event>,
                seen_commit: SeenCommit,
            }
            #[async_trait::async_trait]
            impl RelayPolicy for Repro1BPolicy {
                async fn on_stored(
                    &self,
                    _ctx: &ConnectionContext,
                    _event: &Event,
                ) -> Result<StoredEffects, String> {
                    let seen = Arc::clone(&self.seen_commit);
                    Ok(StoredEffects::new(WriteEffects {
                        emit: self.emit.clone(),
                        ..Default::default()
                    })
                    .on_commit(move |c| {
                        *seen.lock().unwrap() = Some((
                            c.trigger_committed,
                            c.emitted.iter().map(|e| e.id).collect(),
                        ));
                    }))
                }
            }

            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(Repro1BPolicy {
                    emit: vec![newer.clone(), del.clone()],
                    seen_commit: Arc::clone(&seen_commit),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            subscribe_until_eose(&mut ws, "watch", vec![FilterSnapshot::new()]).await;

            ws.send(Message::Text(
                encode_client_message(&ClientMessage::Event(trigger.clone()))
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();

            let mut broadcast_ids = Vec::new();
            loop {
                let Some(Ok(Message::Text(txt))) = ws.next().await else {
                    panic!("expected OK");
                };
                match decode_relay_message(txt.as_str()).unwrap() {
                    Some(RelayMessage::Event { event, .. }) => broadcast_ids.push(event.id),
                    Some(RelayMessage::Ok {
                        event_id,
                        accepted: true,
                        ..
                    }) if event_id == trigger.id => break,
                    _ => {}
                }
            }
            drop(ws);
            handle.shutdown().await;

            assert_eq!(broadcast_ids, vec![del.id]);
            assert_eq!(*seen_commit.lock().unwrap(), Some((false, vec![del.id])));
            assert!(
                store
                    .query(&[FilterSnapshot::new().ids([trigger.id, newer.id])], None)
                    .unwrap()
                    .is_empty(),
                "deleted trigger and emitted event must not remain stored"
            );
            assert_eq!(store.latest(&coord).unwrap().latest, None);
            if !use_coord_tag {
                assert!(store.is_deleted(&trigger.id, &trigger.pubkey).unwrap());
            }
        }
    }

    #[tokio::test]
    async fn batch_overlay_coordinate_fallback_when_top_candidate_is_id_deleted() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");
        let v_older = signed(&relay, 30_000, "v1", 100, vec![Tag::identifier("room")]).await;
        let v_newer = signed(&relay, 30_000, "v2", 200, vec![Tag::identifier("room")]).await;
        let coord = v_older.coordinate().unwrap();

        struct EmitPolicy {
            emit: Vec<Event>,
            seen_emitted: Arc<StdMutex<Vec<EventId>>>,
        }
        #[async_trait::async_trait]
        impl RelayPolicy for EmitPolicy {
            async fn on_stored(
                &self,
                _ctx: &ConnectionContext,
                _event: &Event,
            ) -> Result<StoredEffects, String> {
                let seen = Arc::clone(&self.seen_emitted);
                Ok(StoredEffects::new(WriteEffects {
                    emit: self.emit.clone(),
                    ..Default::default()
                })
                .on_commit(move |c| {
                    *seen.lock().unwrap() = c.emitted.iter().map(|e| e.id).collect();
                }))
            }
        }

        // Repro 2A: `v_newer` is ID-deleted in store; lower-ranked `v_older` must survive
        // regardless of candidate order in `emit`.
        for emit_order in [
            vec![v_older.clone(), v_newer.clone()],
            vec![v_newer.clone(), v_older.clone()],
        ] {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            store.write(&[EventChange {
                mark_deleted: vec![DeletionTarget::Id {
                    id: v_newer.id,
                    author: v_newer.pubkey,
                }],
                ..Default::default()
            }]);
            store.flush();

            let seen_emitted = Arc::new(StdMutex::new(Vec::new()));
            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(EmitPolicy {
                    emit: emit_order,
                    seen_emitted: Arc::clone(&seen_emitted),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            subscribe_until_eose(&mut ws, "watch", vec![FilterSnapshot::new()]).await;

            let trigger = signed(&alice, KIND_TEXT_NOTE, "go", 300, vec![]).await;
            ws.send(Message::Text(
                encode_client_message(&ClientMessage::Event(trigger.clone()))
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();

            let mut broadcast_ids = Vec::new();
            loop {
                let Some(Ok(Message::Text(txt))) = ws.next().await else {
                    panic!("expected OK");
                };
                match decode_relay_message(txt.as_str()).unwrap() {
                    Some(RelayMessage::Event { event, .. }) => broadcast_ids.push(event.id),
                    Some(RelayMessage::Ok {
                        event_id,
                        accepted: true,
                        ..
                    }) if event_id == trigger.id => break,
                    _ => {}
                }
            }
            drop(ws);
            handle.shutdown().await;

            assert_eq!(broadcast_ids, vec![trigger.id, v_older.id]);
            assert_eq!(*seen_emitted.lock().unwrap(), vec![v_older.id]);
            assert_eq!(
                store.latest(&coord).unwrap().latest.map(|r| r.id),
                Some(v_older.id)
            );
        }

        // Repro 2B: `v_newer` is ID-deleted by an intra-batch NIP-09 kind 5 (placed either
        // before or after `v_newer`); `v_older` must survive.
        let del_newer = signed(
            &relay,
            fava_primitives::KIND_EVENT_DELETION,
            "del-v2",
            250,
            vec![Tag::event(v_newer.id)],
        )
        .await;
        for emit_order in [
            vec![v_older.clone(), v_newer.clone(), del_newer.clone()],
            vec![del_newer.clone(), v_older.clone(), v_newer.clone()],
        ] {
            let store: Arc<dyn EventCache> =
                Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
            let seen_emitted = Arc::new(StdMutex::new(Vec::new()));
            let handle = RelayServer::builder(Arc::clone(&store))
                .policy(EmitPolicy {
                    emit: emit_order,
                    seen_emitted: Arc::clone(&seen_emitted),
                })
                .build()
                .bind("127.0.0.1:0")
                .await
                .unwrap();

            let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
            subscribe_until_eose(&mut ws, "watch", vec![FilterSnapshot::new()]).await;

            let trigger = signed(&alice, KIND_TEXT_NOTE, "go-2b", 301, vec![]).await;
            ws.send(Message::Text(
                encode_client_message(&ClientMessage::Event(trigger.clone()))
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();

            let mut broadcast_ids = Vec::new();
            loop {
                let Some(Ok(Message::Text(txt))) = ws.next().await else {
                    panic!("expected OK");
                };
                match decode_relay_message(txt.as_str()).unwrap() {
                    Some(RelayMessage::Event { event, .. }) => broadcast_ids.push(event.id),
                    Some(RelayMessage::Ok {
                        event_id,
                        accepted: true,
                        ..
                    }) if event_id == trigger.id => break,
                    _ => {}
                }
            }
            drop(ws);
            handle.shutdown().await;

            assert_eq!(broadcast_ids.len(), 3);
            assert!(broadcast_ids.contains(&trigger.id));
            assert!(broadcast_ids.contains(&v_older.id));
            assert!(broadcast_ids.contains(&del_newer.id));
            assert!(!broadcast_ids.contains(&v_newer.id));

            let committed_ids = seen_emitted.lock().unwrap().clone();
            assert_eq!(committed_ids.len(), 2);
            assert!(committed_ids.contains(&v_older.id));
            assert!(committed_ids.contains(&del_newer.id));
            assert_eq!(
                store.latest(&coord).unwrap().latest.map(|r| r.id),
                Some(v_older.id)
            );
            assert!(store.is_deleted(&v_newer.id, &v_newer.pubkey).unwrap());
        }
    }

    #[tokio::test]
    async fn commit_deduplicates_ephemeral_events_across_stacked_policies() {
        let alice = TestAccount::new("alice");
        let relay = TestAccount::new("relay");
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));

        let ephem = signed(
            &relay,
            20_001,
            "shared-ephem",
            Timestamp::now().as_secs(),
            vec![],
        )
        .await;
        type SeenCommit = Arc<StdMutex<Option<(bool, Vec<EventId>)>>>;
        let seen_a: SeenCommit = Arc::new(StdMutex::new(None));
        let seen_b: SeenCommit = Arc::new(StdMutex::new(None));

        struct EmitEphemPolicy {
            ephem: Event,
            seen: SeenCommit,
        }
        #[async_trait::async_trait]
        impl RelayPolicy for EmitEphemPolicy {
            async fn on_stored(
                &self,
                _ctx: &ConnectionContext,
                _event: &Event,
            ) -> Result<StoredEffects, String> {
                let seen = Arc::clone(&self.seen);
                Ok(StoredEffects::new(WriteEffects {
                    emit: vec![self.ephem.clone()],
                    ..Default::default()
                })
                .on_commit(move |c| {
                    *seen.lock().unwrap() = Some((
                        c.trigger_committed,
                        c.emitted.iter().map(|e| e.id).collect(),
                    ));
                }))
            }
        }

        let handle = RelayServer::builder(Arc::clone(&store))
            .policy(EmitEphemPolicy {
                ephem: ephem.clone(),
                seen: Arc::clone(&seen_a),
            })
            .policy(EmitEphemPolicy {
                ephem: ephem.clone(),
                seen: Arc::clone(&seen_b),
            })
            .build()
            .bind("127.0.0.1:0")
            .await
            .unwrap();

        let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
        subscribe_until_eose(&mut ws, "watch", vec![FilterSnapshot::new()]).await;

        let trigger = signed(&alice, KIND_TEXT_NOTE, "trig", 100, vec![]).await;
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Event(trigger.clone()))
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();

        let mut broadcast_ids = Vec::new();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected OK");
            };
            match decode_relay_message(txt.as_str()).unwrap() {
                Some(RelayMessage::Event { event, .. }) => broadcast_ids.push(event.id),
                Some(RelayMessage::Ok {
                    event_id,
                    accepted: true,
                    ..
                }) if event_id == trigger.id => break,
                _ => {}
            }
        }
        drop(ws);
        handle.shutdown().await;

        assert_eq!(broadcast_ids, vec![trigger.id, ephem.id]);
        assert_eq!(*seen_a.lock().unwrap(), Some((true, vec![ephem.id])));
        assert_eq!(*seen_b.lock().unwrap(), Some((true, vec![ephem.id])));
        assert_eq!(store.count().unwrap(), 1); // trigger only; ephemeral is never stored
    }
}
