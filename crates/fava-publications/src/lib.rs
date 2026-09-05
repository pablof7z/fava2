//! Durable, local-first publication ownership.
//!
//! This crate defines the storage contract.  Backends receive complete opaque
//! owner levels; publication policy never depends on a database API.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_accounts::{Accounts, SignError};
use fava_events::{AcceptanceError, Clock, EventStore, Events, RelayUrl, SystemClock};
use nostr::prelude::{Event, EventBuilder, EventId, Kind, PublicKey, Tags, Timestamp};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// Stable identity of one accepted app intention.  It is deliberately distinct
/// from a Nostr event id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicationId(u128);

impl PublicationId {
    pub fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        Self((nanos << 32) | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32))
    }

    /// Stable process and persistence identity used to correlate semantic
    /// send demand with the corresponding relay-owned wire work.
    pub const fn get(self) -> u128 {
        self.0
    }

    fn parse(value: &str) -> Result<Self, StoreFailure> {
        u128::from_str_radix(value, 16)
            .map(Self)
            .map_err(|_| StoreFailure::new("invalid persisted publication id"))
    }
}

impl Default for PublicationId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for PublicationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", self.0)
    }
}

/// The app supplies one complete event input and one destination mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationInput {
    event: EventInput,
    write_relays: WriteRelays,
}

impl PublicationInput {
    pub fn builder(event: EventBuilder, write_relays: WriteRelays) -> Self {
        Self {
            event: EventInput::Builder(event),
            write_relays,
        }
    }

    pub fn signed(event: Event, write_relays: WriteRelays) -> Self {
        Self {
            event: EventInput::Signed(event),
            write_relays,
        }
    }

    pub fn event(&self) -> &EventInput {
        &self.event
    }
    pub fn write_relays(&self) -> &WriteRelays {
        &self.write_relays
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventInput {
    Builder(EventBuilder),
    Signed(Event),
}

/// Explicit destinations are closed; routed work deliberately remains open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteRelays {
    Routed,
    To(BTreeSet<RelayUrl>),
}

impl WriteRelays {
    pub fn to(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self::To(relays.into_iter().collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterializationState {
    WaitingForSigner,
    Signing,
    AwaitingEventAcceptance { event: Event },
    Accepted { event_id: EventId },
    SigningRefused,
    EventRefused,
    EventAcceptanceFailed,
}

impl MaterializationState {
    pub fn event_id(&self) -> Option<EventId> {
        match self {
            Self::AwaitingEventAcceptance { event } => Some(event.id),
            Self::Accepted { event_id } => Some(*event_id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryState {
    Waiting,
    Accepted,
    Refused,
    Stopped,
}

impl DeliveryState {
    fn terminal(self) -> bool {
        matches!(self, Self::Accepted | Self::Refused | Self::Stopped)
    }
}

/// Why Publications durably acquired a relay destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationReason {
    Explicit,
    Routed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    relay: RelayUrl,
    event_id: EventId,
    state: DeliveryState,
    reason: DestinationReason,
}

impl Delivery {
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    pub fn event_id(&self) -> EventId {
        self.event_id
    }
    pub fn state(&self) -> DeliveryState {
        self.state
    }
    pub fn reason(&self) -> DestinationReason {
        self.reason
    }
}

/// Complete durable state of one publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationState {
    id: PublicationId,
    author: PublicKey,
    input: EventInput,
    write_relays: WriteRelays,
    pending_projection: bool,
    candidate: Option<Event>,
    materialization: MaterializationState,
    deliveries: BTreeMap<RelayUrl, Delivery>,
}

/// The locally visible, unverified half of an accepted publication.  This is
/// intentionally not an `EventRecord`: Events remains the only owner of
/// verified event truth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingProjection {
    publication_id: PublicationId,
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    content: String,
    created_at: Option<Timestamp>,
    event_id: Option<EventId>,
}

impl PendingProjection {
    pub fn publication_id(&self) -> PublicationId {
        self.publication_id
    }
    pub fn author(&self) -> PublicKey {
        self.author
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn tags(&self) -> &Tags {
        &self.tags
    }
    pub fn content(&self) -> &str {
        &self.content
    }
    pub fn created_at(&self) -> Option<Timestamp> {
        self.created_at
    }
    pub fn event_id(&self) -> Option<EventId> {
        self.event_id
    }
}

impl PublicationState {
    pub fn id(&self) -> PublicationId {
        self.id
    }
    pub fn author(&self) -> PublicKey {
        self.author
    }
    pub fn input(&self) -> &EventInput {
        &self.input
    }
    pub fn write_relays(&self) -> &WriteRelays {
        &self.write_relays
    }
    pub fn pending_projection(&self) -> bool {
        self.pending_projection
    }
    pub fn materialization(&self) -> &MaterializationState {
        &self.materialization
    }
    pub fn deliveries(&self) -> impl Iterator<Item = &Delivery> {
        self.deliveries.values()
    }

    pub fn pending_projection_data(&self) -> Option<PendingProjection> {
        if !self.pending_projection {
            return None;
        }
        let (kind, tags, content, created_at) = match &self.input {
            EventInput::Builder(builder) => (
                builder.kind,
                builder.tags.clone(),
                builder.content.clone(),
                builder.created_at,
            ),
            EventInput::Signed(event) => (
                event.kind,
                event.tags.clone(),
                event.content.clone(),
                Some(event.created_at),
            ),
        };
        Some(PendingProjection {
            publication_id: self.id,
            author: self.author,
            kind,
            tags,
            content,
            created_at,
            event_id: self.candidate.as_ref().map(|event| event.id),
        })
    }

    /// True only for a closed destination set whose materialization has ended
    /// or whose exact deliveries are all terminal.
    pub fn is_terminal(&self) -> bool {
        let WriteRelays::To(destinations) = &self.write_relays else {
            return false;
        };
        match self.materialization {
            MaterializationState::SigningRefused
            | MaterializationState::EventRefused
            | MaterializationState::EventAcceptanceFailed => true,
            MaterializationState::Accepted { event_id } => destinations.iter().all(|relay| {
                self.deliveries.get(relay).is_some_and(|delivery| {
                    delivery.event_id == event_id && delivery.state.terminal()
                })
            }),
            _ => false,
        }
    }

    /// Stronger than terminality: a non-empty explicit set all accepted the
    /// exact materialized event.
    pub fn all_destinations_accepted(&self) -> bool {
        let WriteRelays::To(destinations) = &self.write_relays else {
            return false;
        };
        let MaterializationState::Accepted { event_id } = self.materialization else {
            return false;
        };
        !destinations.is_empty()
            && destinations.iter().all(|relay| {
                self.deliveries.get(relay).is_some_and(|delivery| {
                    delivery.event_id == event_id && delivery.state == DeliveryState::Accepted
                })
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicationsCondition {
    Running,
    Failed(StoreFailure),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationsSnapshot {
    revision: u64,
    condition: PublicationsCondition,
    publications: Arc<BTreeMap<PublicationId, PublicationState>>,
}

impl PublicationsSnapshot {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn condition(&self) -> &PublicationsCondition {
        &self.condition
    }
    pub fn publication(&self, id: PublicationId) -> Option<&PublicationState> {
        self.publications.get(&id)
    }
    pub fn publications(&self) -> impl Iterator<Item = &PublicationState> {
        self.publications.values()
    }
    pub fn send_demand(&self) -> Vec<SendDemand> {
        if !matches!(self.condition, PublicationsCondition::Running) {
            return Vec::new();
        }
        self.publications
            .values()
            .flat_map(|publication| {
                let MaterializationState::Accepted { event_id } = publication.materialization
                else {
                    return Vec::new();
                };
                let Some(event) = publication.candidate.clone() else {
                    return Vec::new();
                };
                publication
                    .deliveries
                    .values()
                    .filter_map(move |delivery| {
                        (delivery.event_id == event_id && delivery.state == DeliveryState::Waiting)
                            .then(|| SendDemand {
                                publication_id: publication.id,
                                relay: delivery.relay.clone(),
                                event: event.clone(),
                            })
                    })
                    .collect()
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendDemand {
    publication_id: PublicationId,
    relay: RelayUrl,
    event: Event,
}

impl SendDemand {
    pub fn publication_id(&self) -> PublicationId {
        self.publication_id
    }
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    pub fn event(&self) -> &Event {
        &self.event
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// Physical persistence outcome.  `Aborted` is usable only for initial
/// acceptance; any later failed transition fails the Publications owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreCommit {
    Committed,
    Aborted,
    Indeterminate(StoreFailure),
}

/// The storage boundary.  `next` is a complete replacement made by
/// Publications; stores do not interpret publication transitions.
pub trait PublicationStore: Clone + Send + Sync + 'static {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure>;
    fn commit(&self, next: PublicationStoreState) -> StoreCommit;
}

#[derive(Debug, Clone, Default)]
pub struct PublicationStoreState {
    revision: u64,
    publications: BTreeMap<PublicationId, PublicationState>,
}

impl PublicationStoreState {
    fn snapshot(&self, condition: PublicationsCondition) -> PublicationsSnapshot {
        PublicationsSnapshot {
            revision: self.revision,
            condition,
            publications: Arc::new(self.publications.clone()),
        }
    }
}

/// Volatile fixture-only PublicationStore.  A queued outcome lets tests prove
/// aborted and indeterminate behavior without pretending this is production.
#[derive(Clone, Default)]
pub struct MemoryPublicationStore {
    state: Arc<Mutex<PublicationStoreState>>,
    outcomes: Arc<Mutex<VecDeque<StoreCommit>>>,
}

impl MemoryPublicationStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn push_outcome(&self, outcome: StoreCommit) {
        self.outcomes
            .lock()
            .expect("memory publication store poisoned")
            .push_back(outcome);
    }
}

impl PublicationStore for MemoryPublicationStore {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        Ok(self
            .state
            .lock()
            .expect("memory publication store poisoned")
            .clone())
    }

    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        let outcome = self
            .outcomes
            .lock()
            .expect("memory publication store poisoned")
            .pop_front();
        match outcome.unwrap_or(StoreCommit::Committed) {
            StoreCommit::Committed => {
                *self
                    .state
                    .lock()
                    .expect("memory publication store poisoned") = next;
                StoreCommit::Committed
            }
            other => other,
        }
    }
}

struct Inner<P: PublicationStore, S: EventStore, C: Clock> {
    store: P,
    accounts: Accounts,
    events: Events<S, C>,
    state: Mutex<PublicationStoreState>,
    condition: Mutex<PublicationsCondition>,
    signal: watch::Sender<u64>,
    transition: Mutex<()>,
}

/// The sole owner of accepted publication intent and delivery progress.
#[derive(Clone)]
pub struct Publications<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    inner: Arc<Inner<P, S, C>>,
}

impl<P: PublicationStore, S: EventStore> Publications<P, S, SystemClock> {
    pub fn new(
        store: P,
        accounts: Accounts,
        events: Events<S, SystemClock>,
    ) -> Result<Self, StoreFailure> {
        Self::with_clock(store, accounts, events)
    }
}

impl<P: PublicationStore, S: EventStore, C: Clock> Publications<P, S, C> {
    pub fn with_clock(
        store: P,
        accounts: Accounts,
        events: Events<S, C>,
    ) -> Result<Self, StoreFailure> {
        let state = store.read()?;
        let (signal, _) = watch::channel(state.revision);
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                accounts,
                events,
                state: Mutex::new(state),
                condition: Mutex::new(PublicationsCondition::Running),
                signal,
                transition: Mutex::new(()),
            }),
        })
    }

    pub fn current(&self) -> PublicationsSnapshot {
        let condition = self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let state = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        state.snapshot(condition)
    }

    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.inner.signal.subscribe()
    }

    pub fn publication(&self, id: PublicationId) -> Publication<P, S, C> {
        Publication {
            publications: self.clone(),
            id,
            receiver: Arc::new(tokio::sync::Mutex::new(self.subscribe_changes())),
        }
    }

    pub fn publish(&self, input: PublicationInput) -> Result<Publication<P, S, C>, PublishError> {
        self.publish_as(input, None)
    }

    pub fn publish_as(
        &self,
        input: PublicationInput,
        selected_account: Option<PublicKey>,
    ) -> Result<Publication<P, S, C>, PublishError> {
        let id = PublicationId::new();
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if let PublicationsCondition::Failed(error) = self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone()
        {
            return Err(PublishError::Failed { id, error });
        }
        let author = match &input.event {
            EventInput::Signed(event) => event.pubkey,
            EventInput::Builder(_) => selected_account
                .or(self.inner.accounts.current_account())
                .ok_or(PublishError::NoCurrentAccount { id })?,
        };
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let deliveries = match &input.write_relays {
            WriteRelays::Routed => BTreeMap::new(),
            WriteRelays::To(relays) => relays
                .iter()
                .map(|relay| {
                    (
                        relay.clone(),
                        Delivery {
                            relay: relay.clone(),
                            event_id: signed_event_id(&input.event),
                            state: DeliveryState::Waiting,
                            reason: DestinationReason::Explicit,
                        },
                    )
                })
                .collect(),
        };
        let materialization = match &input.event {
            EventInput::Builder(_) => MaterializationState::WaitingForSigner,
            EventInput::Signed(event) => MaterializationState::AwaitingEventAcceptance {
                event: event.clone(),
            },
        };
        next.revision += 1;
        next.publications.insert(
            id,
            PublicationState {
                id,
                author,
                input: input.event,
                write_relays: input.write_relays,
                pending_projection: true,
                candidate: match &materialization {
                    MaterializationState::AwaitingEventAcceptance { event } => Some(event.clone()),
                    _ => None,
                },
                materialization,
                deliveries,
            },
        );
        match self.inner.store.commit(next.clone()) {
            StoreCommit::Committed => {
                *self.inner.state.lock().expect("Publications lock poisoned") = next;
                self.inner.signal.send_replace(self.current().revision());
                Ok(self.publication(id))
            }
            StoreCommit::Aborted => Err(PublishError::Aborted { id }),
            StoreCommit::Indeterminate(error) => {
                self.fail(error.clone());
                Err(PublishError::Indeterminate { id, error })
            }
        }
    }

    /// Consume current Accounts availability once.  It never signs a supplied
    /// event and it never retries a materialization ending.
    pub fn advance_signing(&self) {
        let ids: Vec<_> = self
            .current()
            .publications()
            .filter(|publication| {
                matches!(
                    publication.materialization,
                    MaterializationState::WaitingForSigner | MaterializationState::Signing
                )
            })
            .map(PublicationState::id)
            .collect();
        for id in ids {
            self.sign_one(id);
        }
    }

    /// Drive the independent Events handoff.  The event may already be present
    /// after a crash; that is the intentional overlap/recovery path.
    pub fn advance_event_acceptance(&self) {
        let ids: Vec<_> = self
            .current()
            .publications()
            .filter(|publication| {
                matches!(
                    publication.materialization,
                    MaterializationState::AwaitingEventAcceptance { .. }
                )
            })
            .map(PublicationState::id)
            .collect();
        for id in ids {
            self.accept_one(id);
        }
    }

    pub fn record_delivery(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        event_id: EventId,
        state: DeliveryState,
    ) -> Result<(), ProgressError> {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        self.ensure_running()?;
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(publication) = next.publications.get_mut(&id) else {
            return Err(ProgressError::UnknownPublication(id));
        };
        let Some(delivery) = publication.deliveries.get_mut(&relay) else {
            return Err(ProgressError::WrongDelivery);
        };
        if delivery.event_id != event_id {
            return Err(ProgressError::WrongDelivery);
        }
        if delivery.state == state {
            return Ok(());
        }
        delivery.state = state;
        self.commit_progress(next)
    }

    /// Adds one route-selected destination to an open routed publication.
    /// Acquiring the same relay again is a no-op: its durable reason and any
    /// exact delivery outcome remain unchanged.
    pub fn acquire_routed_destination(
        &self,
        id: PublicationId,
        relay: RelayUrl,
    ) -> Result<(), ProgressError> {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        self.ensure_running()?;
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(publication) = next.publications.get_mut(&id) else {
            return Err(ProgressError::UnknownPublication(id));
        };
        if !matches!(publication.write_relays, WriteRelays::Routed) {
            return Err(ProgressError::ExplicitDestinations);
        }
        if publication.deliveries.contains_key(&relay) {
            return Ok(());
        }
        publication.deliveries.insert(
            relay.clone(),
            Delivery {
                relay,
                event_id: publication
                    .materialization
                    .event_id()
                    .unwrap_or_else(|| signed_event_id(&publication.input)),
                state: DeliveryState::Waiting,
                reason: DestinationReason::Routed,
            },
        );
        self.commit_progress(next)
    }

    fn sign_one(&self, id: PublicationId) {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return;
        }
        let publication = match self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .publications
            .get(&id)
            .cloned()
        {
            Some(value) => value,
            None => return,
        };
        let EventInput::Builder(builder) = publication.input else {
            return;
        };
        if matches!(
            publication.materialization,
            MaterializationState::WaitingForSigner
        ) {
            let mut next = self
                .inner
                .state
                .lock()
                .expect("Publications lock poisoned")
                .clone();
            next.publications
                .get_mut(&id)
                .expect("publication vanished")
                .materialization = MaterializationState::Signing;
            let _ = self.commit_progress(next);
            return;
        }
        if !matches!(publication.materialization, MaterializationState::Signing) {
            return;
        }
        let result = self.inner.accounts.sign(builder, Some(publication.author));
        let materialization = match result {
            Ok(event) => MaterializationState::AwaitingEventAcceptance { event },
            Err(SignError::SignerUnavailable(_) | SignError::UnknownAccount(_)) => return,
            Err(_) => MaterializationState::SigningRefused,
        };
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let publication = next
            .publications
            .get_mut(&id)
            .expect("publication vanished");
        if !matches!(publication.materialization, MaterializationState::Signing) {
            return;
        }
        if let MaterializationState::AwaitingEventAcceptance { event } = &materialization {
            for delivery in publication.deliveries.values_mut() {
                delivery.event_id = event.id;
            }
            publication.candidate = Some(event.clone());
        }
        publication.materialization = materialization;
        let _ = self.commit_progress(next);
    }

    fn accept_one(&self, id: PublicationId) {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return;
        }
        let event = match self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .publications
            .get(&id)
            .map(|publication| &publication.materialization)
        {
            Some(MaterializationState::AwaitingEventAcceptance { event }) => event.clone(),
            _ => return,
        };
        let materialization = match self.inner.events.accept(event.clone(), None) {
            Ok(_) => MaterializationState::Accepted { event_id: event.id },
            Err(AcceptanceError::BadId | AcceptanceError::BadSignature) => {
                MaterializationState::EventRefused
            }
            Err(AcceptanceError::Store(_)) => MaterializationState::EventAcceptanceFailed,
        };
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let publication = next
            .publications
            .get_mut(&id)
            .expect("publication vanished");
        if !matches!(
            publication.materialization,
            MaterializationState::AwaitingEventAcceptance { .. }
        ) {
            return;
        }
        publication.materialization = materialization;
        if matches!(
            publication.materialization,
            MaterializationState::Accepted { .. }
        ) {
            publication.pending_projection = false;
        }
        let _ = self.commit_progress(next);
    }

    fn ensure_running(&self) -> Result<(), ProgressError> {
        match self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone()
        {
            PublicationsCondition::Running => Ok(()),
            PublicationsCondition::Failed(error) => Err(ProgressError::Failed(error)),
        }
    }

    fn commit_progress(&self, mut next: PublicationStoreState) -> Result<(), ProgressError> {
        next.revision += 1;
        match self.inner.store.commit(next.clone()) {
            StoreCommit::Committed => {
                *self.inner.state.lock().expect("Publications lock poisoned") = next;
                self.inner.signal.send_replace(self.current().revision());
                Ok(())
            }
            StoreCommit::Aborted => {
                let error =
                    StoreFailure::new("publication store aborted a post-acceptance transition");
                self.fail(error.clone());
                Err(ProgressError::Failed(error))
            }
            StoreCommit::Indeterminate(error) => {
                self.fail(error.clone());
                Err(ProgressError::Failed(error))
            }
        }
    }

    fn fail(&self, error: StoreFailure) {
        let mut condition = self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned");
        if matches!(*condition, PublicationsCondition::Running) {
            *condition = PublicationsCondition::Failed(error);
            let revision = self
                .inner
                .state
                .lock()
                .expect("Publications lock poisoned")
                .revision;
            self.inner.signal.send_replace(revision);
        }
    }
}

/// A retained identity; dropping it never changes durable publication state.
#[derive(Clone)]
pub struct Publication<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    publications: Publications<P, S, C>,
    id: PublicationId,
    receiver: Arc<tokio::sync::Mutex<watch::Receiver<u64>>>,
}

impl<P: PublicationStore, S: EventStore, C: Clock> Publication<P, S, C> {
    pub fn id(&self) -> PublicationId {
        self.id
    }
    pub fn current(&self) -> Option<PublicationState> {
        self.publications.current().publication(self.id).cloned()
    }
    pub fn condition(&self) -> PublicationsCondition {
        self.publications.current().condition().clone()
    }
    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.publications.subscribe_changes()
    }

    /// Wake-only edge for this owner.  Reread `current()` and `condition()`
    /// after every wake; a failed owner is not a terminal publication result.
    pub async fn changed(&self) -> bool {
        self.receiver.lock().await.changed().await.is_ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    NoCurrentAccount {
        id: PublicationId,
    },
    Aborted {
        id: PublicationId,
    },
    Indeterminate {
        id: PublicationId,
        error: StoreFailure,
    },
    Failed {
        id: PublicationId,
        error: StoreFailure,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressError {
    Failed(StoreFailure),
    UnknownPublication(PublicationId),
    WrongDelivery,
    ExplicitDestinations,
}

fn signed_event_id(input: &EventInput) -> EventId {
    match input {
        EventInput::Signed(event) => event.id,
        EventInput::Builder(_) => EventId::from_byte_array([0; EventId::LEN]),
    }
}

#[derive(Serialize, Deserialize)]
struct WireState {
    revision: u64,
    publications: Vec<WirePublication>,
}
#[derive(Serialize, Deserialize)]
struct WirePublication {
    id: String,
    author: String,
    input: WireInput,
    write_relays: WireRelays,
    pending_projection: bool,
    candidate: Option<String>,
    materialization: WireMaterialization,
    deliveries: Vec<WireDelivery>,
}
#[derive(Serialize, Deserialize)]
enum WireInput {
    Builder {
        kind: u16,
        tags: String,
        content: String,
        created_at: Option<u64>,
    },
    Signed(String),
}
#[derive(Serialize, Deserialize)]
enum WireRelays {
    Routed,
    To(Vec<String>),
}
#[derive(Serialize, Deserialize)]
enum WireMaterialization {
    WaitingForSigner,
    Signing,
    AwaitingEventAcceptance(String),
    Accepted(String),
    SigningRefused,
    EventRefused,
    EventAcceptanceFailed,
}
#[derive(Serialize, Deserialize)]
struct WireDelivery {
    relay: String,
    event_id: String,
    state: u8,
    reason: u8,
}

/// Backend support: serializes a complete owner level, including exact input.
pub fn encode_store_state(state: &PublicationStoreState) -> Result<Vec<u8>, StoreFailure> {
    let publications = state
        .publications
        .values()
        .map(|publication| {
            let input = match &publication.input {
                EventInput::Builder(builder) => WireInput::Builder {
                    kind: builder.kind.as_u16(),
                    tags: serde_json::to_string(&builder.tags).map_err(codec)?,
                    content: builder.content.clone(),
                    created_at: builder.created_at.map(|time| time.as_secs()),
                },
                EventInput::Signed(event) => {
                    WireInput::Signed(serde_json::to_string(event).map_err(codec)?)
                }
            };
            let write_relays = match &publication.write_relays {
                WriteRelays::Routed => WireRelays::Routed,
                WriteRelays::To(relays) => {
                    WireRelays::To(relays.iter().map(ToString::to_string).collect())
                }
            };
            let materialization = match &publication.materialization {
                MaterializationState::WaitingForSigner => WireMaterialization::WaitingForSigner,
                MaterializationState::Signing => WireMaterialization::Signing,
                MaterializationState::AwaitingEventAcceptance { event } => {
                    WireMaterialization::AwaitingEventAcceptance(
                        serde_json::to_string(event).map_err(codec)?,
                    )
                }
                MaterializationState::Accepted { event_id } => {
                    WireMaterialization::Accepted(event_id.to_string())
                }
                MaterializationState::SigningRefused => WireMaterialization::SigningRefused,
                MaterializationState::EventRefused => WireMaterialization::EventRefused,
                MaterializationState::EventAcceptanceFailed => {
                    WireMaterialization::EventAcceptanceFailed
                }
            };
            Ok(WirePublication {
                id: publication.id.to_string(),
                author: publication.author.to_string(),
                input,
                write_relays,
                pending_projection: publication.pending_projection,
                candidate: publication
                    .candidate
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(codec)?,
                materialization,
                deliveries: publication
                    .deliveries
                    .values()
                    .map(|delivery| WireDelivery {
                        relay: delivery.relay.to_string(),
                        event_id: delivery.event_id.to_string(),
                        state: match delivery.state {
                            DeliveryState::Waiting => 0,
                            DeliveryState::Accepted => 1,
                            DeliveryState::Refused => 2,
                            DeliveryState::Stopped => 3,
                        },
                        reason: match delivery.reason {
                            DestinationReason::Explicit => 0,
                            DestinationReason::Routed => 1,
                        },
                    })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, StoreFailure>>()?;
    serde_json::to_vec(&WireState {
        revision: state.revision,
        publications,
    })
    .map_err(codec)
}

/// Backend support: reconstructs only complete durable owner levels.
pub fn decode_store_state(bytes: &[u8]) -> Result<PublicationStoreState, StoreFailure> {
    let wire: WireState = serde_json::from_slice(bytes).map_err(codec)?;
    let mut publications = BTreeMap::new();
    for publication in wire.publications {
        let id = PublicationId::parse(&publication.id)?;
        let author = PublicKey::parse(&publication.author)
            .map_err(|_| StoreFailure::new("invalid persisted publication author"))?;
        let input = match publication.input {
            WireInput::Builder {
                kind,
                tags,
                content,
                created_at,
            } => EventInput::Builder(EventBuilder {
                kind: Kind::from(kind),
                tags: serde_json::from_str::<Tags>(&tags).map_err(codec)?,
                content,
                created_at: created_at.map(Timestamp::from_secs),
            }),
            WireInput::Signed(event) => {
                EventInput::Signed(serde_json::from_str(&event).map_err(codec)?)
            }
        };
        let write_relays = match publication.write_relays {
            WireRelays::Routed => WriteRelays::Routed,
            WireRelays::To(relays) => WriteRelays::To(
                relays
                    .into_iter()
                    .map(|relay| {
                        RelayUrl::parse(&relay)
                            .map_err(|_| StoreFailure::new("invalid persisted relay"))
                    })
                    .collect::<Result<_, _>>()?,
            ),
        };
        let materialization = match publication.materialization {
            WireMaterialization::WaitingForSigner => MaterializationState::WaitingForSigner,
            WireMaterialization::Signing => MaterializationState::Signing,
            WireMaterialization::AwaitingEventAcceptance(event) => {
                MaterializationState::AwaitingEventAcceptance {
                    event: serde_json::from_str(&event).map_err(codec)?,
                }
            }
            WireMaterialization::Accepted(id) => MaterializationState::Accepted {
                event_id: EventId::parse(&id)
                    .map_err(|_| StoreFailure::new("invalid persisted event id"))?,
            },
            WireMaterialization::SigningRefused => MaterializationState::SigningRefused,
            WireMaterialization::EventRefused => MaterializationState::EventRefused,
            WireMaterialization::EventAcceptanceFailed => {
                MaterializationState::EventAcceptanceFailed
            }
        };
        let deliveries = publication
            .deliveries
            .into_iter()
            .map(|delivery| {
                Ok((
                    RelayUrl::parse(&delivery.relay)
                        .map_err(|_| StoreFailure::new("invalid persisted delivery relay"))?,
                    Delivery {
                        relay: RelayUrl::parse(&delivery.relay)
                            .map_err(|_| StoreFailure::new("invalid persisted delivery relay"))?,
                        event_id: EventId::parse(&delivery.event_id).map_err(|_| {
                            StoreFailure::new("invalid persisted delivery event id")
                        })?,
                        state: match delivery.state {
                            0 => DeliveryState::Waiting,
                            1 => DeliveryState::Accepted,
                            2 => DeliveryState::Refused,
                            3 => DeliveryState::Stopped,
                            _ => return Err(StoreFailure::new("invalid persisted delivery state")),
                        },
                        reason: match delivery.reason {
                            0 => DestinationReason::Explicit,
                            1 => DestinationReason::Routed,
                            _ => {
                                return Err(StoreFailure::new("invalid persisted delivery reason"));
                            }
                        },
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, StoreFailure>>()?;
        let candidate = publication
            .candidate
            .map(|event| serde_json::from_str(&event).map_err(codec))
            .transpose()?;
        publications.insert(
            id,
            PublicationState {
                id,
                author,
                input,
                write_relays,
                pending_projection: publication.pending_projection,
                candidate,
                materialization,
                deliveries,
            },
        );
    }
    Ok(PublicationStoreState {
        revision: wire.revision,
        publications,
    })
}

fn codec(error: serde_json::Error) -> StoreFailure {
    StoreFailure::new(format!("publication codec failure: {error}"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use fava_accounts::{Signer, SignerAvailability, SignerError};
    use fava_event_store_memory::MemoryEventStore;
    use fava_events::{EventCoordinate, Events, RelayUrl};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp, UnsignedEvent};

    use super::*;

    fn relay(value: &str) -> RelayUrl {
        RelayUrl::parse(value).unwrap()
    }
    fn signed(keys: &Keys, content: &str) -> Event {
        EventBuilder::new(Kind::TextNote, content)
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(keys)
            .unwrap()
    }
    fn owner(
        store: MemoryPublicationStore,
    ) -> Publications<MemoryPublicationStore, MemoryEventStore> {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        Publications::new(store, Accounts::new(), events).unwrap()
    }

    struct CountingSigner {
        keys: Keys,
        calls: Arc<AtomicUsize>,
    }

    impl Signer for CountingSigner {
        fn public_key(&self) -> PublicKey {
            self.keys.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(SignerError::new("signed input must not ask Accounts"))
        }
    }

    #[test]
    fn signed_event_never_needs_an_account_and_keeps_exact_identity() {
        let store = MemoryPublicationStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let accounts = Accounts::new();
        let account = Keys::generate();
        accounts
            .add_signer(Arc::new(CountingSigner {
                keys: account.clone(),
                calls: Arc::clone(&calls),
            }))
            .unwrap();
        accounts.select_account(account.public_key()).unwrap();
        let publications = Publications::new(
            store,
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let keys = Keys::generate();
        let event = signed(&keys, "externally signed");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay("wss://one.example")]),
            ))
            .unwrap();

        publications.advance_signing();
        assert!(matches!(
            publication.current().unwrap().materialization(),
            MaterializationState::AwaitingEventAcceptance { .. }
        ));
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        assert_eq!(state.author(), keys.public_key());
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(!state.pending_projection());
        assert_eq!(publications.current().send_demand()[0].event(), &event);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "Accounts was never invoked"
        );
    }

    #[test]
    fn aborted_acceptance_has_an_attempted_id_but_no_visible_fact() {
        let store = MemoryPublicationStore::new();
        store.push_outcome(StoreCommit::Aborted);
        let publications = owner(store);
        let error = match publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "no"),
            WriteRelays::to([]),
        )) {
            Err(error) => error,
            Ok(_) => panic!("acceptance unexpectedly committed"),
        };
        let PublishError::Aborted { id } = error else {
            panic!("expected aborted")
        };
        assert!(publications.current().publication(id).is_none());
        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Running
        ));
    }

    #[test]
    fn indeterminate_acceptance_fails_the_owner_without_exposing_the_attempt() {
        let store = MemoryPublicationStore::new();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "uncertain fsync",
        )));
        let publications = owner(store);
        let error = match publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "no"),
            WriteRelays::to([]),
        )) {
            Err(error) => error,
            Ok(_) => panic!("acceptance unexpectedly committed"),
        };
        let PublishError::Indeterminate { id, .. } = error else {
            panic!("expected indeterminate")
        };
        assert!(publications.current().publication(id).is_none());
        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Failed(_)
        ));
    }

    #[test]
    fn post_acceptance_failure_freezes_pending_overlap_and_withdraws_demand() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let event = signed(&Keys::generate(), "overlap");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay("wss://one.example")]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Aborted);

        publications.advance_event_acceptance();

        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Failed(_)
        ));
        let state = publication.current().unwrap();
        assert!(state.pending_projection());
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(publications.current().send_demand().is_empty());
        assert!(!state.is_terminal());
    }

    #[test]
    fn indeterminate_after_events_acceptance_freezes_the_same_overlap() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let event = signed(&Keys::generate(), "overlap");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay("wss://one.example")]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new("lost ack")));

        publications.advance_event_acceptance();

        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
        let state = publication.current().unwrap();
        assert!(state.pending_projection());
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(publications.current().send_demand().is_empty());
        assert!(!state.is_terminal());
    }

    #[test]
    fn failed_owner_rejects_new_acceptance() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "first"),
                WriteRelays::to([]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Aborted);
        publications.advance_event_acceptance();

        assert!(matches!(
            publications.publish(PublicationInput::signed(
                signed(&Keys::generate(), "second"),
                WriteRelays::to([]),
            )),
            Err(PublishError::Failed { .. })
        ));
        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
    }

    #[tokio::test]
    async fn failed_owner_wakes_a_publication_handle_once_with_failure_visible() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "wake"),
                WriteRelays::to([]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new("lost ack")));

        publications.advance_event_acceptance();
        assert!(publication.changed().await);
        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), publication.changed())
                .await
                .is_err()
        );
    }

    #[test]
    fn explicit_terminality_uses_only_the_fixed_exact_delivery_set() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store);
        let event = signed(&Keys::generate(), "deliver");
        let r1 = relay("wss://one.example");
        let r2 = relay("wss://two.example");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::To(BTreeSet::from([r1.clone(), r2.clone()])),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        assert!(!publication.current().unwrap().is_terminal());
        publications
            .record_delivery(
                publication.id(),
                r1.clone(),
                event.id,
                DeliveryState::Accepted,
            )
            .unwrap();
        assert!(!publication.current().unwrap().is_terminal());
        publications
            .record_delivery(
                publication.id(),
                r2.clone(),
                event.id,
                DeliveryState::Refused,
            )
            .unwrap();
        let state = publication.current().unwrap();
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
        assert_eq!(
            publications.record_delivery(
                publication.id(),
                relay("wss://wrong.example"),
                event.id,
                DeliveryState::Accepted
            ),
            Err(ProgressError::WrongDelivery)
        );
    }

    #[test]
    fn explicit_local_stop_is_terminal_without_all_acceptance() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "stopped");
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        publications
            .record_delivery(publication.id(), relay, event.id, DeliveryState::Stopped)
            .unwrap();

        let state = publication.current().unwrap();
        assert!(matches!(
            state.materialization(),
            MaterializationState::Accepted { .. }
        ));
        assert!(matches!(
            state.deliveries().next().unwrap().state(),
            DeliveryState::Stopped
        ));
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[test]
    fn explicit_relay_silence_stays_waiting_and_nonterminal() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "silent");
        let publication = publications
            .publish(PublicationInput::signed(
                event,
                WriteRelays::to([relay("wss://one.example"), relay("wss://two.example")]),
            ))
            .unwrap();
        publications.advance_event_acceptance();

        let state = publication.current().unwrap();
        assert!(
            state
                .deliveries()
                .all(|delivery| delivery.state() == DeliveryState::Waiting)
        );
        assert!(!state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[test]
    fn builder_waits_for_its_selected_account_then_signs_once() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, accounts, events).unwrap();
        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "draft"),
                WriteRelays::to([]),
            ))
            .unwrap();
        publications.advance_signing();
        assert!(matches!(
            publication.current().unwrap().materialization(),
            MaterializationState::Signing
        ));
        publications.advance_signing();
        assert_eq!(publication.current().unwrap().author(), keys.public_key());
        assert!(matches!(
            publication.current().unwrap().materialization(),
            MaterializationState::AwaitingEventAcceptance { .. }
        ));
    }

    #[test]
    fn empty_explicit_set_is_terminal_only_after_materialization_and_never_all_accepted() {
        let publications = owner(MemoryPublicationStore::new());
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "local"),
                WriteRelays::to([]),
            ))
            .unwrap();
        assert!(!publication.current().unwrap().is_terminal());
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[test]
    fn routed_work_is_never_terminal_and_wrong_event_cannot_settle_a_delivery() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "routed");
        let routed = publications
            .publish(PublicationInput::signed(event.clone(), WriteRelays::Routed))
            .unwrap();
        publications.advance_event_acceptance();
        assert!(!routed.current().unwrap().is_terminal());
        assert!(!routed.current().unwrap().all_destinations_accepted());

        let relay = relay("wss://one.example");
        let explicit = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        assert_eq!(
            publications.record_delivery(
                explicit.id(),
                relay,
                EventId::from_byte_array([7; EventId::LEN]),
                DeliveryState::Accepted
            ),
            Err(ProgressError::WrongDelivery),
        );
        assert!(!explicit.current().unwrap().is_terminal());
    }

    #[test]
    fn settled_routed_work_acquires_a_later_destination_without_becoming_terminal() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "routed acquisition");
        let publication = publications
            .publish(PublicationInput::signed(event.clone(), WriteRelays::Routed))
            .unwrap();
        publications.advance_event_acceptance();
        assert!(publications.current().send_demand().is_empty());
        assert!(!publication.current().unwrap().is_terminal());

        let relay = relay("wss://later.example");
        publications
            .acquire_routed_destination(publication.id(), relay.clone())
            .unwrap();
        let state = publication.current().unwrap();
        let delivery = state.deliveries().next().unwrap();
        assert_eq!(delivery.relay(), &relay);
        assert_eq!(delivery.reason(), DestinationReason::Routed);
        assert_eq!(delivery.state(), DeliveryState::Waiting);
        assert_eq!(publications.current().send_demand().len(), 1);
        publications
            .record_delivery(publication.id(), relay, event.id, DeliveryState::Accepted)
            .unwrap();
        assert!(publications.current().send_demand().is_empty());
        assert!(!publication.current().unwrap().is_terminal());
    }

    #[test]
    fn dropping_a_handle_does_not_cancel_its_durable_publication() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "retained");
        let relay = relay("wss://one.example");
        let id = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap()
            .id();

        publications.advance_event_acceptance();
        let reopened = publications.publication(id);
        assert!(reopened.current().is_some());
        assert_eq!(publications.current().send_demand().len(), 1);
        publications
            .record_delivery(id, relay, event.id, DeliveryState::Accepted)
            .unwrap();
        assert!(reopened.current().unwrap().is_terminal());
    }

    #[test]
    fn repeated_signed_bytes_create_independent_publications_and_demands() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "same bytes");
        let relay = relay("wss://one.example");
        let first = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        let second = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        assert_ne!(first.id(), second.id());
        publications.advance_event_acceptance();
        assert_eq!(publications.current().send_demand().len(), 2);
        publications
            .record_delivery(first.id(), relay, event.id, DeliveryState::Accepted)
            .unwrap();
        assert!(first.current().unwrap().is_terminal());
        assert!(!second.current().unwrap().is_terminal());
    }

    #[test]
    fn replaceable_race_keeps_the_original_publication_to_one_event_id() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, accounts, events.clone()).unwrap();
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::Metadata, "first update")
                    .custom_created_at(Timestamp::from_secs(1)),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_signing();
        publications.advance_signing();
        let first_id = publication
            .current()
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();
        let winner = EventBuilder::new(Kind::Metadata, "newer winner")
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap();
        events.accept(winner.clone(), None).unwrap();
        publications.advance_event_acceptance();

        let state = publication.current().unwrap();
        assert_eq!(state.materialization().event_id(), Some(first_id));
        assert_eq!(publications.current().send_demand()[0].event().id, first_id);
        assert_eq!(
            events.current().unwrap().winner(&EventCoordinate {
                author: keys.public_key(),
                kind: Kind::Metadata,
                identifier: String::new(),
            }),
            Some(winner.id)
        );
        publications
            .record_delivery(publication.id(), relay, first_id, DeliveryState::Accepted)
            .unwrap();
        assert!(publication.current().unwrap().is_terminal());
    }

    #[test]
    fn concurrent_replaceable_updates_keep_independent_ids_and_deliveries() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, accounts, events.clone()).unwrap();
        let relay = relay("wss://one.example");
        let first = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::Metadata, "first")
                    .custom_created_at(Timestamp::from_secs(1)),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        let second = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::Metadata, "second")
                    .custom_created_at(Timestamp::from_secs(2)),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_signing();
        publications.advance_signing();
        publications.advance_event_acceptance();
        let first_event = first
            .current()
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();
        let second_event = second
            .current()
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();

        assert_ne!(first.id(), second.id());
        assert_ne!(first_event, second_event);
        assert_eq!(publications.current().send_demand().len(), 2);
        assert_eq!(
            events.current().unwrap().winner(&EventCoordinate {
                author: keys.public_key(),
                kind: Kind::Metadata,
                identifier: String::new(),
            }),
            Some(second_event)
        );
        publications
            .record_delivery(first.id(), relay, first_event, DeliveryState::Accepted)
            .unwrap();
        assert!(first.current().unwrap().is_terminal());
        assert!(!second.current().unwrap().is_terminal());
    }

    #[derive(Clone)]
    struct CommitThenIndeterminateStore(MemoryPublicationStore);

    impl PublicationStore for CommitThenIndeterminateStore {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.0.read()
        }
        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            assert!(matches!(self.0.commit(next), StoreCommit::Committed));
            StoreCommit::Indeterminate(StoreFailure::new("lost commit acknowledgement"))
        }
    }

    #[test]
    fn indeterminate_acceptance_may_reappear_only_after_reconstruction() {
        let durable = MemoryPublicationStore::new();
        let store = CommitThenIndeterminateStore(durable.clone());
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, Accounts::new(), events).unwrap();
        let error = match publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "maybe"),
            WriteRelays::to([]),
        )) {
            Err(error) => error,
            Ok(_) => panic!("must report uncertainty"),
        };
        let PublishError::Indeterminate { id, .. } = error else {
            panic!("expected indeterminate")
        };
        assert!(publications.current().publication(id).is_none());
        drop(publications);

        let recovered_events = Events::new(MemoryEventStore::new()).unwrap();
        let recovered = Publications::new(durable, Accounts::new(), recovered_events).unwrap();
        assert!(recovered.current().publication(id).is_some());
    }

    #[test]
    fn indeterminate_acceptance_may_be_absent_after_reconstruction() {
        let durable = MemoryPublicationStore::new();
        durable.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "lost commit acknowledgement",
        )));
        let publications = owner(durable.clone());
        let error = publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "maybe absent"),
            WriteRelays::to([]),
        ));
        let Err(PublishError::Indeterminate { id, .. }) = error else {
            panic!("must report uncertainty")
        };
        assert!(publications.current().publication(id).is_none());
        drop(publications);

        let recovered = owner(durable);
        assert!(recovered.current().publication(id).is_none());
    }
}
