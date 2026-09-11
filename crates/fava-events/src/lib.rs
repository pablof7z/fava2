//! Accepted Nostr event ownership and its storage boundary.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
#[cfg(test)]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_live::{Changes, Live, Notification, Value};
use nostr::prelude::{Event, EventId, Filter, Kind, PublicKey, Timestamp};
pub use nostr::types::RelayUrl;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

/// A monotonically increasing committed Events revision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl Revision {
    /// The revision of an empty Events level.
    pub const INITIAL: Self = Self(0);

    /// Returns this revision's monotonically increasing integer value.
    pub const fn get(self) -> u64 {
        self.0
    }

    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// The NIP-01 identity whose current winner is selected by Events.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventCoordinate {
    pub author: PublicKey,
    pub kind: Kind,
    pub identifier: String,
}

/// One canonical event together with factual relay occurrences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRecord {
    event: Arc<Event>,
    occurrences: BTreeSet<RelayUrl>,
}

impl EventRecord {
    /// Returns the accepted event itself.
    pub fn event(&self) -> &Event {
        &self.event
    }

    /// Clones the shared accepted event handle.
    pub fn event_arc(&self) -> Arc<Event> {
        Arc::clone(&self.event)
    }

    /// Returns relays where this exact event was factually observed.
    pub fn occurrences(&self) -> &BTreeSet<RelayUrl> {
        &self.occurrences
    }
}

#[derive(Debug, Clone)]
struct StoredEvent {
    record: EventRecord,
    coordinate: Option<EventCoordinate>,
    expired: bool,
}

type OrderKey = (Reverse<Timestamp>, EventId);
type ExpirationKey = (Timestamp, EventId);

/// A complete coherent committed Events level.
#[derive(Debug, Clone)]
pub struct EventsSnapshot {
    revision: Revision,
    events: BTreeMap<EventId, StoredEvent>,
    winners: BTreeMap<EventCoordinate, EventId>,
    deleted_ids: BTreeMap<EventId, BTreeSet<PublicKey>>,
    deleted_coordinates: BTreeMap<EventCoordinate, Timestamp>,
    visible: BTreeSet<EventId>,
    global: BTreeSet<OrderKey>,
    by_author: BTreeMap<PublicKey, BTreeSet<OrderKey>>,
    by_kind: BTreeMap<Kind, BTreeSet<OrderKey>>,
    by_tag: BTreeMap<(char, String), BTreeSet<OrderKey>>,
    expiration_index: BTreeSet<ExpirationKey>,
    changes: VecDeque<EventChange>,
    change_floor: Revision,
}

impl Default for EventsSnapshot {
    fn default() -> Self {
        Self {
            revision: Revision::INITIAL,
            events: BTreeMap::new(),
            winners: BTreeMap::new(),
            deleted_ids: BTreeMap::new(),
            deleted_coordinates: BTreeMap::new(),
            visible: BTreeSet::new(),
            global: BTreeSet::new(),
            by_author: BTreeMap::new(),
            by_kind: BTreeMap::new(),
            by_tag: BTreeMap::new(),
            expiration_index: BTreeSet::new(),
            changes: VecDeque::new(),
            change_floor: Revision::INITIAL,
        }
    }
}

impl EventsSnapshot {
    /// Returns the revision of this complete Events level.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Returns the number of accepted events, including hidden or expired facts.
    pub fn accepted_len(&self) -> usize {
        self.events.len()
    }

    /// Returns the number of events currently visible to queries.
    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// Returns one accepted record by event id.
    ///
    /// # Arguments
    ///
    /// * `id` - exact Nostr event identifier to retrieve
    pub fn record(&self, id: &EventId) -> Option<EventRecord> {
        self.events.get(id).map(|stored| stored.record.clone())
    }

    /// Returns the current winning event id for a replaceable coordinate.
    ///
    /// # Arguments
    ///
    /// * `coordinate` - author, kind, and identifier whose winner is requested
    pub fn winner(&self, coordinate: &EventCoordinate) -> Option<EventId> {
        self.winners.get(coordinate).copied()
    }

    /// Returns the next visible event expiration, if any.
    pub fn earliest_expiration(&self) -> Option<Timestamp> {
        self.expiration_index
            .first()
            .map(|(expiration, _)| *expiration)
    }

    /// Returns bounded changes after a previously observed revision.
    ///
    /// # Arguments
    ///
    /// * `revision` - last complete revision the caller successfully read
    pub fn changes_since(&self, revision: Revision) -> ChangesSince {
        if revision < self.change_floor {
            return ChangesSince::SnapshotRequired;
        }
        ChangesSince::Changes(
            self.changes
                .iter()
                .filter(|change| change.revision > revision)
                .cloned()
                .collect(),
        )
    }

    /// Evaluate NIP-01 filter alternatives over current visible accepted events.
    /// `required_occurrences` is `None` for From and `Some` for OnlyFrom.
    pub fn query(
        &self,
        filters: &[Filter],
        required_occurrences: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<EventRecord> {
        let mut result = BTreeMap::<EventId, EventRecord>::new();
        for filter in filters {
            let candidates: Vec<EventId> = if let Some(ids) = &filter.ids {
                ids.iter().copied().collect()
            } else if let Some(authors) = &filter.authors {
                authors
                    .iter()
                    .flat_map(|author| self.by_author.get(author).into_iter().flatten())
                    .map(|(_, id)| *id)
                    .collect()
            } else if let Some((tag, values)) = filter.generic_tags.iter().next() {
                values
                    .iter()
                    .flat_map(|value| {
                        self.by_tag
                            .get(&(tag.as_char(), value.clone()))
                            .into_iter()
                            .flatten()
                    })
                    .map(|(_, id)| *id)
                    .collect()
            } else if let Some(kinds) = &filter.kinds {
                kinds
                    .iter()
                    .flat_map(|kind| self.by_kind.get(kind).into_iter().flatten())
                    .map(|(_, id)| *id)
                    .collect()
            } else {
                self.global.iter().map(|(_, id)| *id).collect()
            };

            let mut matches: Vec<&StoredEvent> = candidates
                .iter()
                .filter(|id| self.visible.contains(id))
                .filter_map(|id| self.events.get(id))
                .filter(|stored| filter.match_event(stored.record.event(), Default::default()))
                .filter(|stored| match required_occurrences {
                    None => true,
                    Some(relays) => {
                        !relays.is_empty()
                            && stored
                                .record
                                .occurrences
                                .iter()
                                .any(|relay| relays.contains(relay))
                    }
                })
                .collect();
            matches.sort_by_key(|stored| {
                (
                    Reverse(stored.record.event.created_at),
                    stored.record.event.id,
                )
            });
            if let Some(limit) = filter.limit {
                matches.truncate(limit);
            }
            for stored in matches {
                result.insert(stored.record.event.id, stored.record.clone());
            }
        }
        let mut result: Vec<_> = result.into_values().collect();
        result.sort_by_key(|record| (Reverse(record.event.created_at), record.event.id));
        result
    }

    /// Compare indexed evaluation with a canonical full scan. Used by conformance tests.
    pub fn query_full_scan(
        &self,
        filters: &[Filter],
        required_occurrences: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<EventRecord> {
        let mut result = BTreeMap::<EventId, EventRecord>::new();
        for filter in filters {
            let mut matches: Vec<&StoredEvent> = self
                .events
                .values()
                .filter(|stored| self.visible.contains(&stored.record.event.id))
                .filter(|stored| filter.match_event(stored.record.event(), Default::default()))
                .filter(|stored| match required_occurrences {
                    None => true,
                    Some(relays) => {
                        !relays.is_empty()
                            && stored
                                .record
                                .occurrences
                                .iter()
                                .any(|relay| relays.contains(relay))
                    }
                })
                .collect();
            matches.sort_by_key(|stored| {
                (
                    Reverse(stored.record.event.created_at),
                    stored.record.event.id,
                )
            });
            if let Some(limit) = filter.limit {
                matches.truncate(limit);
            }
            for stored in matches {
                result.insert(stored.record.event.id, stored.record.clone());
            }
        }
        let mut result: Vec<_> = result.into_values().collect();
        result.sort_by_key(|record| (Reverse(record.event.created_at), record.event.id));
        result
    }

    #[doc(hidden)]
    /// Bounds retained transition descriptions without evicting canonical events.
    pub fn retain_changes(&mut self, limit: usize) {
        while self.changes.len() > limit {
            if let Some(change) = self.changes.pop_front() {
                self.change_floor = change.revision;
            }
        }
    }
}

/// A bounded description of one committed transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventChange {
    pub revision: Revision,
    pub affected_ids: BTreeSet<EventId>,
    pub affected_coordinates: BTreeSet<EventCoordinate>,
}

/// Bounded answer to a request for changes after a prior revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesSince {
    Changes(Vec<EventChange>),
    SnapshotRequired,
}

/// The opaque complete replacement produced by one Events decision.
pub struct EventStoreMutation {
    next: EventsSnapshot,
}

impl EventStoreMutation {
    fn new(next: EventsSnapshot) -> Self {
        Self { next }
    }

    #[doc(hidden)]
    /// Reveals the complete replacement level selected by Events.
    pub fn into_snapshot(self) -> EventsSnapshot {
        self.next
    }
}

/// The result of deciding against one coherent store view.
pub enum EventStoreDecision<T> {
    Commit {
        mutation: Box<EventStoreMutation>,
        output: T,
    },
    NoChange(T),
}

/// What a fallible EventStore knows about a failed transaction.
///
/// `NotCommitted` proves the complete Events mutation is absent. An
/// `Indeterminate` result preserves all-or-nothing atomicity, but the caller
/// must reread durable state before deciding whether the mutation survived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventStoreTransactionError<E> {
    NotCommitted(E),
    Indeterminate(E),
}

/// Required two-door storage boundary beneath Events.
///
/// Events serializes calls to this synchronous boundary with its native
/// transition lock. Implementations must not synchronously reenter the same
/// Events owner or invoke its observers from `read` or `transact`.
pub trait EventStore: Clone + Send + Sync + 'static {
    /// Backend-specific failure type for reading one complete Events level.
    type Error: Send + Sync + 'static;

    /// Reads one complete coherent Events level.
    fn read(&self) -> Result<EventsSnapshot, Self::Error>;

    /// Decides and conditionally commits one complete Events transition.
    ///
    /// # Arguments
    ///
    /// * `decide` - callback selecting a no-op or opaque replacement from the snapshot
    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>>;
}

/// The durable representation of a complete Events level is deliberately
/// opaque to stores.  Stores persist these bytes atomically and hand them back
/// to Events, which remains the only place that assigns semantic meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventStoreCodecError(String);

impl EventStoreCodecError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for EventStoreCodecError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for EventStoreCodecError {}

#[derive(Serialize, Deserialize)]
struct PersistedSnapshot {
    revision: u64,
    events: Vec<PersistedEvent>,
    deleted_ids: Vec<(String, Vec<String>)>,
    deleted_coordinates: Vec<(PersistedCoordinate, u64)>,
    changes: Vec<PersistedChange>,
    change_floor: u64,
}

#[derive(Serialize, Deserialize)]
struct PersistedEvent {
    event: String,
    occurrences: Vec<String>,
    expired: bool,
}

#[derive(Serialize, Deserialize)]
struct PersistedCoordinate {
    author: String,
    kind: u16,
    identifier: String,
}

#[derive(Serialize, Deserialize)]
struct PersistedChange {
    revision: u64,
    affected_ids: Vec<String>,
    affected_coordinates: Vec<PersistedCoordinate>,
}

impl From<&EventCoordinate> for PersistedCoordinate {
    fn from(coordinate: &EventCoordinate) -> Self {
        Self {
            author: coordinate.author.to_string(),
            kind: coordinate.kind.as_u16(),
            identifier: coordinate.identifier.clone(),
        }
    }
}

impl TryFrom<PersistedCoordinate> for EventCoordinate {
    type Error = EventStoreCodecError;

    fn try_from(coordinate: PersistedCoordinate) -> Result<Self, Self::Error> {
        Ok(Self {
            author: PublicKey::from_str(&coordinate.author)
                .map_err(|error| EventStoreCodecError::new(error.to_string()))?,
            kind: Kind::from(coordinate.kind),
            identifier: coordinate.identifier,
        })
    }
}

/// Encode a complete coherent Events level for durable storage.
pub fn encode_events_snapshot(snapshot: &EventsSnapshot) -> Result<Vec<u8>, EventStoreCodecError> {
    let persisted = PersistedSnapshot {
        revision: snapshot.revision.get(),
        events: snapshot
            .events
            .values()
            .map(|stored| PersistedEvent {
                event: stored.record.event().as_json(),
                occurrences: stored
                    .record
                    .occurrences()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                expired: stored.expired,
            })
            .collect(),
        deleted_ids: snapshot
            .deleted_ids
            .iter()
            .map(|(id, authors)| {
                (
                    id.to_string(),
                    authors.iter().map(ToString::to_string).collect(),
                )
            })
            .collect(),
        deleted_coordinates: snapshot
            .deleted_coordinates
            .iter()
            .map(|(coordinate, timestamp)| (coordinate.into(), timestamp.as_secs()))
            .collect(),
        changes: snapshot
            .changes
            .iter()
            .map(|change| PersistedChange {
                revision: change.revision.get(),
                affected_ids: change
                    .affected_ids
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                affected_coordinates: change
                    .affected_coordinates
                    .iter()
                    .map(PersistedCoordinate::from)
                    .collect(),
            })
            .collect(),
        change_floor: snapshot.change_floor.get(),
    };
    serde_json::to_vec(&persisted).map_err(|error| EventStoreCodecError::new(error.to_string()))
}

/// Decode one complete Events level persisted by [`encode_events_snapshot`].
/// All query indexes are rebuilt from canonical facts before the level is made
/// available to a caller.
pub fn decode_events_snapshot(bytes: &[u8]) -> Result<EventsSnapshot, EventStoreCodecError> {
    let persisted: PersistedSnapshot = serde_json::from_slice(bytes)
        .map_err(|error| EventStoreCodecError::new(error.to_string()))?;
    let mut snapshot = EventsSnapshot {
        revision: Revision(persisted.revision),
        change_floor: Revision(persisted.change_floor),
        ..EventsSnapshot::default()
    };
    for persisted_event in persisted.events {
        let event = Event::from_json(&persisted_event.event)
            .map_err(|error| EventStoreCodecError::new(error.to_string()))?;
        let occurrences = persisted_event
            .occurrences
            .into_iter()
            .map(|relay| {
                RelayUrl::parse(&relay)
                    .map_err(|error| EventStoreCodecError::new(error.to_string()))
            })
            .collect::<Result<_, _>>()?;
        let id = event.id;
        snapshot.events.insert(
            id,
            StoredEvent {
                coordinate: coordinate_for(&event),
                record: EventRecord {
                    event: Arc::new(event),
                    occurrences,
                },
                expired: persisted_event.expired,
            },
        );
    }
    for (id, authors) in persisted.deleted_ids {
        let id =
            EventId::from_str(&id).map_err(|error| EventStoreCodecError::new(error.to_string()))?;
        let authors = authors
            .into_iter()
            .map(|author| {
                PublicKey::from_str(&author)
                    .map_err(|error| EventStoreCodecError::new(error.to_string()))
            })
            .collect::<Result<_, _>>()?;
        snapshot.deleted_ids.insert(id, authors);
    }
    for (coordinate, timestamp) in persisted.deleted_coordinates {
        snapshot
            .deleted_coordinates
            .insert(coordinate.try_into()?, Timestamp::from_secs(timestamp));
    }
    snapshot.changes = persisted
        .changes
        .into_iter()
        .map(|change| {
            Ok(EventChange {
                revision: Revision(change.revision),
                affected_ids: change
                    .affected_ids
                    .into_iter()
                    .map(|id| {
                        EventId::from_str(&id)
                            .map_err(|error| EventStoreCodecError::new(error.to_string()))
                    })
                    .collect::<Result<_, _>>()?,
                affected_coordinates: change
                    .affected_coordinates
                    .into_iter()
                    .map(TryInto::try_into)
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect::<Result<_, EventStoreCodecError>>()?;
    for (id, stored) in &snapshot.events {
        if let Some(coordinate) = &stored.coordinate {
            match snapshot
                .winners
                .get(coordinate)
                .and_then(|winner| snapshot.events.get(winner))
            {
                Some(current) if !wins_over(stored.record.event(), current.record.event()) => {}
                _ => {
                    snapshot.winners.insert(coordinate.clone(), *id);
                }
            }
        }
        if !stored.expired
            && let Some(expiration) = expiration_for(stored.record.event())
        {
            snapshot.expiration_index.insert((expiration, *id));
        }
    }
    rebuild_indexes(&mut snapshot);
    Ok(snapshot)
}

/// Absolute wall clock and wait boundary owned by Events, never EventStore.
pub trait Clock: Clone + Send + Sync + 'static {
    /// Returns the current absolute timestamp.
    fn now(&self) -> Timestamp;

    /// Resolves after the given absolute deadline is reached.
    ///
    /// # Arguments
    ///
    /// * `deadline` - absolute timestamp at which the wait completes
    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

/// Clock backed by the system wall clock and Tokio sleep.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    /// Returns the current system timestamp.
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    /// Waits using Tokio until the supplied system-time deadline.
    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(async move {
            let now = Timestamp::now();
            if deadline > now {
                tokio::time::sleep(std::time::Duration::from_secs(
                    deadline.as_secs() - now.as_secs(),
                ))
                .await;
            }
        })
    }
}

/// A deterministic clock for owner tests and the executable lifecycle proof.
#[derive(Debug, Clone)]
pub struct ManualClock {
    sender: watch::Sender<Timestamp>,
}

impl ManualClock {
    /// Creates a deterministic clock beginning at `initial`.
    ///
    /// # Arguments
    ///
    /// * `initial` - initial absolute timestamp returned by [`Clock::now`]
    pub fn new(initial: Timestamp) -> Self {
        let (sender, _) = watch::channel(initial);
        Self { sender }
    }

    /// Moves the clock forward or backward and wakes pending waits.
    ///
    /// # Arguments
    ///
    /// * `now` - timestamp the clock should report after this call
    pub fn set(&self, now: Timestamp) {
        self.sender.send_replace(now);
    }
}

impl Clock for ManualClock {
    /// Returns the manually controlled current timestamp.
    fn now(&self) -> Timestamp {
        *self.sender.borrow()
    }

    /// Waits until [`Self::set`] advances the clock to this deadline.
    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        let mut receiver = self.sender.subscribe();
        Box::pin(async move {
            while *receiver.borrow_and_update() < deadline {
                if receiver.changed().await.is_err() {
                    return;
                }
            }
        })
    }
}

/// Failure while verifying or durably accepting an event.
#[derive(Debug, PartialEq, Eq)]
pub enum AcceptanceError<E> {
    BadId,
    BadSignature,
    ExpiryBlocked,
    Closed,
    Store(E),
    Indeterminate(E),
}

/// Failure while resuming expiry scheduling after a storage interruption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpiryRecoveryError<E> {
    Closed,
    Store(E),
    Indeterminate(E),
}

/// The Events owner's process condition.
///
/// `ExpiryBlocked` means an autonomous expiry read or transaction failed. The
/// owner performs no retry by itself; the application must explicitly call
/// [`Events::recover_expiry`] after restoring storage availability.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EventsCondition {
    #[default]
    Running,
    ExpiryBlocked,
    Closed,
}

struct EventsInner<S: EventStore, C: Clock> {
    store: S,
    clock: C,
    transition: Mutex<()>,
    signal: watch::Sender<Revision>,
    condition: Mutex<EventsCondition>,
    condition_signal: watch::Sender<EventsCondition>,
    expiry: Mutex<ExpiryWait>,
    expiry_changed: watch::Sender<u64>,
    stopped: AtomicBool,
    tasks: TaskTracker,
    watches: Mutex<Vec<Weak<WatchShared>>>,
    #[cfg(test)]
    verification_attempts: AtomicU64,
}

impl<S: EventStore, C: Clock> Drop for EventsInner<S, C> {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.expiry_changed
            .send_modify(|generation| *generation += 1);
        self.tasks.close();
    }
}

#[derive(Debug, Default)]
struct ExpiryWait {
    generation: u64,
    deadline: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy)]
struct ExpiryRegistration {
    generation: u64,
    deadline: Timestamp,
}

struct Installed<T> {
    output: T,
    revision: Revision,
    next_expiry: Option<Timestamp>,
    visible: VisibleChange,
}

impl<T> Installed<T> {
    fn from_snapshot(output: T, snapshot: &EventsSnapshot) -> Self {
        Self {
            output,
            revision: snapshot.revision(),
            next_expiry: snapshot.earliest_expiration(),
            visible: VisibleChange::default(),
        }
    }
}

/// Which events became visible and which stopped being visible in one commit.
#[derive(Default)]
struct VisibleChange {
    added: Vec<EventRecord>,
    removed: Vec<EventId>,
}

impl VisibleChange {
    fn between(before: &BTreeSet<EventId>, after: &EventsSnapshot) -> Self {
        Self {
            added: after
                .visible
                .difference(before)
                .filter_map(|id| after.events.get(id).map(|stored| stored.record.clone()))
                .collect(),
            removed: before.difference(&after.visible).copied().collect(),
        }
    }
}

/// A change reported by a [`Watch`].
#[derive(Debug, Clone)]
pub enum Change {
    /// A matching event became visible.
    Added(EventRecord),
    /// A previously reported event stopped being visible: it was deleted,
    /// expired, or replaced by a newer version.
    Removed(EventId),
}

struct WatchState {
    reported: BTreeSet<EventId>,
    queue: Vec<Change>,
    queued: u64,
}

struct WatchShared {
    filters: Mutex<Vec<Filter>>,
    state: Mutex<WatchState>,
    signal: Value<u64>,
    owner: Weak<dyn Refilter>,
}

/// Rereads the store for a watch whose filters change, in commit order.
trait Refilter: Send + Sync {
    fn refilter(&self, watch: &WatchShared, filters: Vec<Filter>) -> Result<(), String>;
}

impl<S: EventStore, C: Clock> Refilter for EventsInner<S, C> {
    fn refilter(&self, watch: &WatchShared, filters: Vec<Filter>) -> Result<(), String> {
        let wake = {
            let _transition = self.transition.lock().expect("Events lock poisoned");
            let matching = self
                .store
                .read()
                .map_err(|_| "reading the event store failed".to_owned())?
                .query(&filters, None);
            *watch.filters.lock().expect("watch lock poisoned") = filters;
            let mut state = watch.state.lock().expect("watch lock poisoned");
            let before = state.queue.len();
            let ids: BTreeSet<EventId> = matching.iter().map(|record| record.event.id).collect();
            let gone: Vec<EventId> = state.reported.difference(&ids).copied().collect();
            for id in gone {
                state.reported.remove(&id);
                state.queue.push(Change::Removed(id));
            }
            for record in matching {
                if state.reported.insert(record.event.id) {
                    state.queue.push(Change::Added(record));
                }
            }
            let queued = (state.queue.len() - before) as u64;
            (queued > 0)
                .then(|| {
                    state.queued += queued;
                    watch.signal.replace(state.queued).ok()
                })
                .flatten()
        };
        if let Some(wake) = wake {
            wake.notify();
        }
        Ok(())
    }
}

impl WatchShared {
    /// Queues what `visible` means for this watch. Returns the wake to send
    /// once the caller's locks are released.
    fn offer(&self, visible: &VisibleChange) -> Option<Notification<u64>> {
        let filters = self.filters.lock().expect("watch lock poisoned");
        let mut state = self.state.lock().expect("watch lock poisoned");
        let before = state.queue.len();
        for record in &visible.added {
            if filters
                .iter()
                .any(|filter| filter.match_event(record.event(), Default::default()))
            {
                state.reported.insert(record.event.id);
                state.queue.push(Change::Added(record.clone()));
            }
        }
        for id in &visible.removed {
            if state.reported.remove(id) {
                state.queue.push(Change::Removed(*id));
            }
        }
        if state.queue.len() == before {
            return None;
        }
        state.queued += (state.queue.len() - before) as u64;
        self.signal.replace(state.queued).ok()
    }
}

/// Stored events matching some filters, then each matching event that becomes
/// visible and each reported event that stops being visible.
///
/// Watching reads only the local store. Dropping the watch unregisters it.
pub struct Watch {
    shared: Arc<WatchShared>,
    current: Vec<EventRecord>,
}

impl Watch {
    /// The stored matches when the watch was created, newest first. A
    /// filter's `limit` applies here only.
    pub fn current(&self) -> &[EventRecord] {
        &self.current
    }

    /// Takes every change queued since the last drain, in commit order.
    pub fn drain(&self) -> Vec<Change> {
        std::mem::take(&mut self.shared.state.lock().expect("watch lock poisoned").queue)
    }

    /// The number of changes queued so far, as a live value that wakes when
    /// more are queued.
    pub fn live(&self) -> Live<u64> {
        self.shared.signal.live()
    }

    /// A cursor that wakes when changes are queued.
    pub fn changes(&self) -> Changes {
        self.live().changes()
    }

    /// Watches `filters` instead: queues the stored matches it did not report
    /// yet and the removal of reported events that no longer match.
    pub fn refilter(&self, filters: Vec<Filter>) -> Result<(), String> {
        let Some(owner) = self.shared.owner.upgrade() else {
            return Err("Events owner is closed".into());
        };
        owner.refilter(&self.shared, filters)
    }
}

/// The sole owner of accepted Nostr event truth.
///
/// A store is mandatory; there is no store-free constructor.
///
/// ```compile_fail
/// use fava_events::Events;
/// let _ = Events::new();
/// ```
pub struct Events<S: EventStore, C: Clock = SystemClock> {
    inner: Arc<EventsInner<S, C>>,
}

impl<S: EventStore, C: Clock> Clone for Events<S, C> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<S: EventStore> Events<S, SystemClock> {
    /// Creates an Events owner using the system clock.
    ///
    /// # Arguments
    ///
    /// * `store` - storage backend that persists complete Events levels
    pub fn new(store: S) -> Result<Self, S::Error> {
        Self::with_clock(store, SystemClock)
    }
}

impl<S: EventStore, C: Clock> Events<S, C> {
    /// Creates an Events owner with an explicit clock implementation.
    ///
    /// # Arguments
    ///
    /// * `store` - storage backend that persists complete Events levels
    /// * `clock` - source of time and expiry wakeups for this owner
    pub fn with_clock(store: S, clock: C) -> Result<Self, S::Error> {
        let initial = store.read()?;
        let (signal, _) = watch::channel(initial.revision());
        let (condition_signal, _) = watch::channel(EventsCondition::Running);
        let (expiry_changed, _) = watch::channel(0);
        let events = Self {
            inner: Arc::new(EventsInner {
                store,
                clock,
                transition: Mutex::new(()),
                signal,
                condition: Mutex::new(EventsCondition::Running),
                condition_signal,
                expiry: Mutex::new(ExpiryWait::default()),
                expiry_changed,
                stopped: AtomicBool::new(false),
                tasks: TaskTracker::new(),
                watches: Mutex::new(Vec::new()),
                #[cfg(test)]
                verification_attempts: AtomicU64::new(0),
            }),
        };
        let registration = events.prepare_expiry(initial.earliest_expiration(), false);
        events.dispatch(Vec::new(), None, false, registration);
        Ok(events)
    }

    /// Watches the stored events matching `filters`.
    ///
    /// The watch starts with the current matches and then queues every later
    /// matching event that becomes visible and the removal of every reported
    /// event that stops being visible, with nothing lost in between.
    pub fn watch(&self, filters: Vec<Filter>) -> Result<Watch, S::Error> {
        let _transition = self.inner.transition.lock().expect("Events lock poisoned");
        let current = self.inner.store.read()?.query(&filters, None);
        let owner: Weak<dyn Refilter> = Arc::downgrade(&self.inner) as Weak<EventsInner<S, C>>;
        let shared = Arc::new(WatchShared {
            filters: Mutex::new(filters),
            owner,
            state: Mutex::new(WatchState {
                reported: current.iter().map(|record| record.event.id).collect(),
                queue: Vec::new(),
                queued: 0,
            }),
            signal: Value::new(0),
        });
        if self.inner.stopped.load(Ordering::Acquire) {
            shared.signal.close();
        } else {
            let mut watches = self.inner.watches.lock().expect("watch registry poisoned");
            watches.retain(|watch| watch.strong_count() != 0);
            watches.push(Arc::downgrade(&shared));
        }
        Ok(Watch { shared, current })
    }

    /// Queues a commit's visible change on every watch. Runs under the
    /// transition lock so watches see commits in order; the returned wakes
    /// are sent after it is released.
    fn offer(&self, visible: &VisibleChange) -> Vec<Notification<u64>> {
        if visible.added.is_empty() && visible.removed.is_empty() {
            return Vec::new();
        }
        let watches: Vec<_> = {
            let mut watches = self.inner.watches.lock().expect("watch registry poisoned");
            watches.retain(|watch| watch.strong_count() != 0);
            watches.iter().filter_map(Weak::upgrade).collect()
        };
        watches
            .iter()
            .filter_map(|watch| watch.offer(visible))
            .collect()
    }

    /// The time on this owner's clock.
    pub fn now(&self) -> Timestamp {
        self.inner.clock.now()
    }

    /// Reads the complete current Events level from storage.
    pub fn current(&self) -> Result<EventsSnapshot, S::Error> {
        self.inner.store.read()
    }

    /// Subscribes to wake notifications for committed Events revisions.
    ///
    /// Reread [`Self::current`] after a wake; revisions are not incremental
    /// change payloads.
    pub fn subscribe_changes(&self) -> watch::Receiver<Revision> {
        self.inner.signal.subscribe()
    }

    /// Returns whether automatic expiry processing is currently running.
    pub fn condition(&self) -> EventsCondition {
        *self
            .inner
            .condition
            .lock()
            .expect("Events condition lock poisoned")
    }

    /// Subscribes to wake notifications for expiry-condition changes.
    pub fn subscribe_condition(&self) -> watch::Receiver<EventsCondition> {
        self.inner.condition_signal.subscribe()
    }

    /// Stops admission immediately. Await the returned future to prove expiry
    /// tasks and their captured resources have been dropped. Retained owner or
    /// store clones still retain storage; immutable snapshots do not.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<S, C> {
        {
            let _transition = self.inner.transition.lock().expect("Events lock poisoned");
            self.inner.stopped.store(true, Ordering::Release);
            let mut expiry = self.inner.expiry.lock().expect("expiry lock poisoned");
            expiry.generation += 1;
            expiry.deadline = None;
            let mut condition = self
                .inner
                .condition
                .lock()
                .expect("Events condition lock poisoned");
            // Preserve the existing failure fact when expiry was blocked.
            if *condition == EventsCondition::Running {
                *condition = EventsCondition::Closed;
            }
        }
        self.dispatch(Vec::new(), None, true, None);
        let watches =
            std::mem::take(&mut *self.inner.watches.lock().expect("watch registry poisoned"));
        for watch in watches.iter().filter_map(Weak::upgrade) {
            watch.signal.close();
        }
        self.inner.tasks.close();
        let tasks = self.inner.tasks.clone();
        async move { tasks.wait().await }
    }

    /// Reads the bounded transition history after a prior revision.
    ///
    /// # Arguments
    ///
    /// * `revision` - last complete Events revision observed by the caller
    pub fn changes_since(&self, revision: Revision) -> Result<ChangesSince, S::Error> {
        Ok(self.inner.store.read()?.changes_since(revision))
    }

    /// Verifies and accepts an event, recording an optional factual relay occurrence.
    ///
    /// # Arguments
    ///
    /// * `event` - signed Nostr event to validate and merge into canonical truth
    /// * `source` - relay where the event was observed, or `None` for local acceptance
    pub fn accept(
        &self,
        event: Event,
        source: Option<RelayUrl>,
    ) -> Result<EventRecord, AcceptanceError<S::Error>> {
        let (result, wakes, notification, condition_changed, registration) = {
            let _transition = self.inner.transition.lock().expect("Events lock poisoned");
            if self.inner.stopped.load(Ordering::Acquire) {
                return Err(AcceptanceError::Closed);
            }
            if self.condition() == EventsCondition::ExpiryBlocked {
                return Err(AcceptanceError::ExpiryBlocked);
            }
            let before = self.inner.store.read().map_err(AcceptanceError::Store)?;
            if let Some(existing) = before.record(&event.id) {
                if existing.event() != &event {
                    if !event.verify_id() {
                        return Err(AcceptanceError::BadId);
                    }
                    if !event.verify_signature() {
                        return Err(AcceptanceError::BadSignature);
                    }
                }
                let source_is_new = source
                    .as_ref()
                    .is_some_and(|relay| !existing.occurrences().contains(relay));
                if !source_is_new {
                    return Ok(existing);
                }
            } else {
                #[cfg(test)]
                self.inner
                    .verification_attempts
                    .fetch_add(1, Ordering::Relaxed);
                if !event.verify_id() {
                    return Err(AcceptanceError::BadId);
                }
                if !event.verify_signature() {
                    return Err(AcceptanceError::BadSignature);
                }
            }

            let now = self.inner.clock.now();
            match self
                .inner
                .store
                .transact(|current| decide_accept(current, event, source, now))
            {
                Ok(installed) => {
                    let notification = self.notification_for(installed.revision);
                    let registration = self.prepare_expiry(installed.next_expiry, false);
                    let wakes = self.offer(&installed.visible);
                    (
                        Ok(installed.output),
                        wakes,
                        notification,
                        false,
                        registration,
                    )
                }
                Err(EventStoreTransactionError::NotCommitted(error)) => {
                    return Err(AcceptanceError::Store(error));
                }
                Err(EventStoreTransactionError::Indeterminate(error)) => {
                    let (wakes, notification, condition_changed, registration) =
                        match self.reconcile_indeterminate(&before.visible) {
                            Some((after, visible)) => {
                                let notification = self.notification_for(after.revision());
                                let registration =
                                    self.prepare_expiry(after.earliest_expiration(), false);
                                let wakes = self.offer(&visible);
                                (wakes, notification, self.restore_expiry(), registration)
                            }
                            None => (Vec::new(), None, self.block_expiry(), None),
                        };
                    (
                        Err(AcceptanceError::Indeterminate(error)),
                        wakes,
                        notification,
                        condition_changed,
                        registration,
                    )
                }
            }
        };
        self.dispatch(wakes, notification, condition_changed, registration);
        result
    }

    /// Retry one expiry reconciliation after the application has restored the
    /// store. This is the only recovery input; Events never polls or retries an
    /// autonomous failure on its own.
    pub fn recover_expiry(&self) -> Result<(), ExpiryRecoveryError<S::Error>> {
        let (result, wakes, notification, condition_changed, registration) = {
            let _transition = self.inner.transition.lock().expect("Events lock poisoned");
            if self.inner.stopped.load(Ordering::Acquire) {
                return Err(ExpiryRecoveryError::Closed);
            }
            if self.condition() == EventsCondition::Running {
                return Ok(());
            }
            let now = self.inner.clock.now();
            let mut before = None;
            match self.inner.store.transact(|current| {
                before = Some(current.visible.clone());
                decide_expire(current, now)
            }) {
                Ok(installed) => {
                    let notification = self.notification_for(installed.revision);
                    let registration = self.prepare_expiry(installed.next_expiry, true);
                    let wakes = self.offer(&installed.visible);
                    (
                        Ok(()),
                        wakes,
                        notification,
                        self.restore_expiry(),
                        registration,
                    )
                }
                Err(EventStoreTransactionError::NotCommitted(error)) => {
                    return Err(ExpiryRecoveryError::Store(error));
                }
                Err(EventStoreTransactionError::Indeterminate(error)) => {
                    let (wakes, notification) = self.reconcile_indeterminate_after(before);
                    (
                        Err(ExpiryRecoveryError::Indeterminate(error)),
                        wakes,
                        notification,
                        self.block_expiry(),
                        None,
                    )
                }
            }
        };
        self.dispatch(wakes, notification, condition_changed, registration);
        result
    }

    fn block_expiry(&self) -> bool {
        let mut condition = self
            .inner
            .condition
            .lock()
            .expect("Events condition lock poisoned");
        if *condition != EventsCondition::ExpiryBlocked {
            *condition = EventsCondition::ExpiryBlocked;
            true
        } else {
            false
        }
    }

    fn restore_expiry(&self) -> bool {
        let mut condition = self
            .inner
            .condition
            .lock()
            .expect("Events condition lock poisoned");
        if *condition != EventsCondition::Running {
            *condition = EventsCondition::Running;
            true
        } else {
            false
        }
    }

    /// Rereads the durable level after an indeterminate commit, with the
    /// visible change from `before` to it.
    fn reconcile_indeterminate(
        &self,
        before: &BTreeSet<EventId>,
    ) -> Option<(EventsSnapshot, VisibleChange)> {
        let after = self.inner.store.read().ok()?;
        let visible = VisibleChange::between(before, &after);
        Some((after, visible))
    }

    fn reconcile_indeterminate_after(
        &self,
        before: Option<BTreeSet<EventId>>,
    ) -> (Vec<Notification<u64>>, Option<Revision>) {
        let Some((after, visible)) = before
            .as_ref()
            .and_then(|before| self.reconcile_indeterminate(before))
        else {
            return (Vec::new(), None);
        };
        (
            self.offer(&visible),
            self.notification_for(after.revision()),
        )
    }

    fn notification_for(&self, revision: Revision) -> Option<Revision> {
        (revision > *self.inner.signal.borrow()).then_some(revision)
    }

    fn prepare_expiry(
        &self,
        deadline: Option<Timestamp>,
        force: bool,
    ) -> Option<ExpiryRegistration> {
        let generation = {
            let mut expiry = self.inner.expiry.lock().expect("expiry lock poisoned");
            if !force && expiry.deadline == deadline {
                return None;
            }
            expiry.generation += 1;
            expiry.deadline = deadline;
            expiry.generation
        };
        let deadline = deadline?;
        Some(ExpiryRegistration {
            generation,
            deadline,
        })
    }

    fn register_expiry(&self, registration: Option<ExpiryRegistration>) {
        let Some(ExpiryRegistration {
            generation,
            deadline,
        }) = registration
        else {
            return;
        };
        let weak = Arc::downgrade(&self.inner);
        let mut changed = self.inner.expiry_changed.subscribe();
        let admission = {
            let _transition = self.inner.transition.lock().expect("Events lock poisoned");
            let expiry = self.inner.expiry.lock().expect("expiry lock poisoned");
            if self.inner.stopped.load(Ordering::Acquire)
                || expiry.generation != generation
                || expiry.deadline != Some(deadline)
            {
                return;
            }
            self.inner.tasks.token()
        };
        // The synchronous Clock callback remains reentrant and outside owner
        // locks. Its reserved admission prevents shutdown completion during
        // the handoff into the tracked task, even if the callback shuts us down.
        let wait = self.inner.clock.wait_until(deadline);
        let task = self.inner.tasks.track_future(async move {
            if *changed.borrow_and_update() != generation {
                return;
            }
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    biased;
                    update = changed.changed() => {
                        if update.is_err() || *changed.borrow_and_update() != generation {
                            return;
                        }
                    }
                    _ = &mut wait => break,
                }
            }
            if let Some(inner) = weak.upgrade() {
                Events { inner }.complete_expiry(generation, deadline);
            }
        });
        drop(admission);
        tokio::spawn(task);
    }

    fn dispatch(
        &self,
        wakes: Vec<Notification<u64>>,
        notification: Option<Revision>,
        condition_changed: bool,
        registration: Option<ExpiryRegistration>,
    ) {
        for wake in wakes {
            wake.notify();
        }
        let generation = self
            .inner
            .expiry
            .lock()
            .expect("expiry lock poisoned")
            .generation;
        self.inner.expiry_changed.send_if_modified(|published| {
            if *published >= generation {
                false
            } else {
                *published = generation;
                true
            }
        });
        if let Some(revision) = notification {
            self.inner.signal.send_modify(|published| {
                *published = (*published).max(revision);
            });
        }
        if condition_changed {
            self.inner.condition_signal.send_modify(|published| {
                let condition = self
                    .inner
                    .condition
                    .lock()
                    .expect("Events condition lock poisoned");
                *published = *condition;
                drop(condition);
            });
        }
        self.register_expiry(registration);
    }

    fn complete_expiry(&self, generation: u64, deadline: Timestamp) {
        let (wakes, notification, condition_changed, registration) = {
            let _transition = self.inner.transition.lock().expect("Events lock poisoned");
            self.complete_expiry_locked(generation, deadline)
        };
        self.dispatch(wakes, notification, condition_changed, registration);
    }

    fn complete_expiry_locked(
        &self,
        generation: u64,
        deadline: Timestamp,
    ) -> (
        Vec<Notification<u64>>,
        Option<Revision>,
        bool,
        Option<ExpiryRegistration>,
    ) {
        if self.inner.stopped.load(Ordering::Acquire) {
            return (Vec::new(), None, false, None);
        }
        {
            let mut expiry = self.inner.expiry.lock().expect("expiry lock poisoned");
            if expiry.generation != generation || expiry.deadline != Some(deadline) {
                return (Vec::new(), None, false, None);
            }
            expiry.deadline = None;
        }
        if self.condition() == EventsCondition::ExpiryBlocked {
            return (Vec::new(), None, false, None);
        }
        let now = self.inner.clock.now();
        let mut before = None;
        match self.inner.store.transact(|current| {
            before = Some(current.visible.clone());
            decide_expire(current, now)
        }) {
            Ok(installed) => {
                let notification = self.notification_for(installed.revision);
                let registration = self.prepare_expiry(installed.next_expiry, true);
                let wakes = self.offer(&installed.visible);
                (wakes, notification, false, registration)
            }
            Err(EventStoreTransactionError::NotCommitted(_)) => {
                (Vec::new(), None, self.block_expiry(), None)
            }
            Err(EventStoreTransactionError::Indeterminate(_)) => {
                let (wakes, notification) = self.reconcile_indeterminate_after(before);
                (wakes, notification, self.block_expiry(), None)
            }
        }
    }
}

fn decide_accept(
    current: &EventsSnapshot,
    event: Event,
    source: Option<RelayUrl>,
    now: Timestamp,
) -> EventStoreDecision<Installed<EventRecord>> {
    let mut next = current.clone();
    let old_visible = next.visible.clone();
    let mut affected_ids = BTreeSet::from([event.id]);
    let mut affected_coordinates = BTreeSet::new();

    if let Some(stored) = next.events.get_mut(&event.id) {
        if let Some(source) = source {
            stored.record.occurrences.insert(source);
            if let Some(coordinate) = &stored.coordinate {
                affected_coordinates.insert(coordinate.clone());
            }
        }
    } else {
        let coordinate = coordinate_for(&event);
        if let Some(coordinate) = &coordinate {
            affected_coordinates.insert(coordinate.clone());
            match next
                .winners
                .get(coordinate)
                .and_then(|id| next.events.get(id))
            {
                Some(previous) if !wins_over(&event, previous.record.event()) => {}
                _ => {
                    next.winners.insert(coordinate.clone(), event.id);
                }
            }
        }
        let expiration = expiration_for(&event);
        let expired = expiration.is_some_and(|expiration| expiration <= now);
        if !expired && let Some(expiration) = expiration {
            next.expiration_index.insert((expiration, event.id));
        }
        let mut occurrences = BTreeSet::new();
        if let Some(source) = source {
            occurrences.insert(source);
        }
        next.events.insert(
            event.id,
            StoredEvent {
                record: EventRecord {
                    event: Arc::new(event.clone()),
                    occurrences,
                },
                coordinate,
                expired,
            },
        );
        if event.kind == Kind::EventDeletion {
            apply_deletion_facts(
                &mut next,
                &event,
                &mut affected_ids,
                &mut affected_coordinates,
            );
        }
    }
    rebuild_indexes(&mut next);
    affected_ids.extend(old_visible.symmetric_difference(&next.visible).copied());
    let visible = VisibleChange::between(&old_visible, &next);
    commit_snapshot(next, affected_ids, affected_coordinates, event.id, visible)
}

fn decide_expire(current: &EventsSnapshot, now: Timestamp) -> EventStoreDecision<Installed<()>> {
    let mut next = current.clone();
    let old_visible = next.visible.clone();
    let mut affected_ids = BTreeSet::new();
    let mut affected_coordinates = BTreeSet::new();
    let due: Vec<_> = next
        .expiration_index
        .iter()
        .take_while(|(expiration, _)| *expiration <= now)
        .copied()
        .collect();
    for (_, id) in &due {
        let stored = next
            .events
            .get_mut(id)
            .expect("expiry index must reference a canonical event");
        stored.expired = true;
        affected_ids.insert(*id);
        if let Some(coordinate) = &stored.coordinate {
            affected_coordinates.insert(coordinate.clone());
        }
    }
    if due.is_empty() {
        return EventStoreDecision::NoChange(Installed::from_snapshot((), current));
    }
    for key in due {
        next.expiration_index.remove(&key);
    }
    rebuild_indexes(&mut next);
    affected_ids.extend(old_visible.symmetric_difference(&next.visible).copied());
    let visible = VisibleChange::between(&old_visible, &next);
    finish_commit(&mut next, affected_ids, affected_coordinates);
    let mut output = Installed::from_snapshot((), &next);
    output.visible = visible;
    EventStoreDecision::Commit {
        mutation: Box::new(EventStoreMutation::new(next)),
        output,
    }
}

fn commit_snapshot(
    mut next: EventsSnapshot,
    affected_ids: BTreeSet<EventId>,
    affected_coordinates: BTreeSet<EventCoordinate>,
    output_id: EventId,
    visible: VisibleChange,
) -> EventStoreDecision<Installed<EventRecord>> {
    finish_commit(&mut next, affected_ids, affected_coordinates);
    let mut output = Installed::from_snapshot(next.events[&output_id].record.clone(), &next);
    output.visible = visible;
    EventStoreDecision::Commit {
        mutation: Box::new(EventStoreMutation::new(next)),
        output,
    }
}

fn finish_commit(
    next: &mut EventsSnapshot,
    affected_ids: BTreeSet<EventId>,
    affected_coordinates: BTreeSet<EventCoordinate>,
) {
    next.revision = next.revision.next();
    next.changes.push_back(EventChange {
        revision: next.revision,
        affected_ids,
        affected_coordinates,
    });
}

fn coordinate_for(event: &Event) -> Option<EventCoordinate> {
    if event.kind.is_replaceable() {
        Some(EventCoordinate {
            author: event.pubkey,
            kind: event.kind,
            identifier: String::new(),
        })
    } else if event.kind.is_addressable() {
        let identifier = event
            .tags
            .iter()
            .find_map(|tag| {
                let row = tag.as_slice();
                (row.first().is_some_and(|name| name == "d"))
                    .then(|| row.get(1).cloned())
                    .flatten()
            })
            .unwrap_or_default();
        Some(EventCoordinate {
            author: event.pubkey,
            kind: event.kind,
            identifier,
        })
    } else {
        None
    }
}

fn wins_over(candidate: &Event, current: &Event) -> bool {
    candidate.created_at > current.created_at
        || (candidate.created_at == current.created_at && candidate.id < current.id)
}

fn expiration_for(event: &Event) -> Option<Timestamp> {
    event
        .tags
        .iter()
        .filter_map(|tag| {
            let row = tag.as_slice();
            if row.first().is_some_and(|name| name == "expiration") {
                row.get(1)
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(Timestamp::from_secs)
            } else {
                None
            }
        })
        .min()
}

fn apply_deletion_facts(
    next: &mut EventsSnapshot,
    deletion: &Event,
    affected_ids: &mut BTreeSet<EventId>,
    affected_coordinates: &mut BTreeSet<EventCoordinate>,
) {
    for tag in deletion.tags.iter() {
        let row = tag.as_slice();
        match row.first().map(String::as_str) {
            Some("e") => {
                if let Some(id) = row.get(1).and_then(|id| EventId::from_str(id).ok()) {
                    next.deleted_ids
                        .entry(id)
                        .or_default()
                        .insert(deletion.pubkey);
                    if next
                        .events
                        .get(&id)
                        .is_some_and(|stored| stored.record.event.pubkey == deletion.pubkey)
                    {
                        affected_ids.insert(id);
                    }
                }
            }
            Some("a") => {
                if let Some(coordinate) = row.get(1).and_then(|value| parse_coordinate(value))
                    && coordinate.author == deletion.pubkey
                {
                    let entry = next
                        .deleted_coordinates
                        .entry(coordinate.clone())
                        .or_insert(deletion.created_at);
                    *entry = (*entry).max(deletion.created_at);
                    affected_coordinates.insert(coordinate.clone());
                    for (id, stored) in &next.events {
                        if stored.coordinate.as_ref() == Some(&coordinate)
                            && stored.record.event.created_at <= deletion.created_at
                        {
                            affected_ids.insert(*id);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_coordinate(value: &str) -> Option<EventCoordinate> {
    let mut parts = value.splitn(3, ':');
    let kind = parts.next()?.parse::<u16>().ok().map(Kind::from)?;
    let author = PublicKey::from_str(parts.next()?).ok()?;
    let identifier = parts.next().unwrap_or_default().to_owned();
    Some(EventCoordinate {
        author,
        kind,
        identifier,
    })
}

fn rebuild_indexes(snapshot: &mut EventsSnapshot) {
    snapshot.visible.clear();
    snapshot.global.clear();
    snapshot.by_author.clear();
    snapshot.by_kind.clear();
    snapshot.by_tag.clear();
    for (id, stored) in &snapshot.events {
        let event = stored.record.event();
        let exact_deleted = snapshot
            .deleted_ids
            .get(id)
            .is_some_and(|authors| authors.contains(&event.pubkey));
        let coordinate_deleted = stored.coordinate.as_ref().is_some_and(|coordinate| {
            snapshot
                .deleted_coordinates
                .get(coordinate)
                .is_some_and(|deleted_at| event.created_at <= *deleted_at)
        });
        let is_winner = stored
            .coordinate
            .as_ref()
            .is_none_or(|coordinate| snapshot.winners.get(coordinate) == Some(id));
        if stored.expired || exact_deleted || coordinate_deleted || !is_winner {
            continue;
        }
        snapshot.visible.insert(*id);
        let order = (Reverse(event.created_at), *id);
        snapshot.global.insert(order);
        snapshot
            .by_author
            .entry(event.pubkey)
            .or_default()
            .insert(order);
        snapshot
            .by_kind
            .entry(event.kind)
            .or_default()
            .insert(order);
        for tag in event.tags.iter() {
            let row = tag.as_slice();
            let Some(name) = row.first() else { continue };
            let Some(value) = row.get(1) else { continue };
            if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() {
                snapshot
                    .by_tag
                    .entry((name.chars().next().expect("one character"), value.clone()))
                    .or_default()
                    .insert(order);
            }
        }
    }
}

/// Proves the production memory backend's error type can carry no failure.
pub const fn memory_error_is_uninhabited(_: Infallible) -> ! {
    unreachable!()
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicBool, AtomicU8};
    use std::sync::{Arc, RwLock};
    use std::time::Duration;

    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

    use super::*;

    const OBSERVATION_BOUND: Duration = Duration::from_secs(2);

    async fn expect_observed_change<T>(receiver: &mut watch::Receiver<T>) {
        tokio::time::timeout(OBSERVATION_BOUND, receiver.changed())
            .await
            .expect("timed out waiting for Events observation")
            .expect("Events observation closed before the expected change");
    }

    #[derive(Clone, Default)]
    struct TestStore(Arc<RwLock<EventsSnapshot>>);

    impl EventStore for TestStore {
        type Error = Infallible;

        fn read(&self) -> Result<EventsSnapshot, Self::Error> {
            Ok(self.0.read().unwrap().clone())
        }

        fn transact<T>(
            &self,
            decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
        ) -> Result<T, EventStoreTransactionError<Self::Error>> {
            let mut state = self.0.write().unwrap();
            match decide(&state) {
                EventStoreDecision::Commit { mutation, output } => {
                    *state = (*mutation).into_snapshot();
                    Ok(output)
                }
                EventStoreDecision::NoChange(output) => Ok(output),
            }
        }
    }

    #[derive(Clone, Default)]
    struct ExpiryFailingStore {
        state: Arc<RwLock<EventsSnapshot>>,
        fail_next_transaction: Arc<AtomicBool>,
    }

    impl EventStore for ExpiryFailingStore {
        type Error = &'static str;

        fn read(&self) -> Result<EventsSnapshot, Self::Error> {
            Ok(self.state.read().unwrap().clone())
        }

        fn transact<T>(
            &self,
            decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
        ) -> Result<T, EventStoreTransactionError<Self::Error>> {
            if self.fail_next_transaction.swap(false, Ordering::Relaxed) {
                return Err(EventStoreTransactionError::NotCommitted(
                    "injected expiry failure",
                ));
            }
            let mut state = self.state.write().unwrap();
            match decide(&state) {
                EventStoreDecision::Commit { mutation, output } => {
                    *state = (*mutation).into_snapshot();
                    Ok(output)
                }
                EventStoreDecision::NoChange(output) => Ok(output),
            }
        }
    }

    #[derive(Clone, Default)]
    struct FaultStore {
        state: Arc<RwLock<EventsSnapshot>>,
        fail_next_read: Arc<AtomicBool>,
        fail_read_after_next_commit: Arc<AtomicBool>,
        next_transaction: Arc<AtomicU8>,
    }

    impl FaultStore {
        const COMMIT: u8 = 0;
        const NOT_COMMITTED: u8 = 1;
        const COMMIT_THEN_INDETERMINATE: u8 = 2;
        const INDETERMINATE_WITHOUT_COMMIT: u8 = 3;

        fn fail_next_read(&self) {
            self.fail_next_read.store(true, Ordering::Relaxed);
        }

        fn fail_read_after_next_commit(&self) {
            self.fail_read_after_next_commit
                .store(true, Ordering::Relaxed);
        }

        fn reject_next_transaction(&self) {
            self.next_transaction
                .store(Self::NOT_COMMITTED, Ordering::Relaxed);
        }

        fn lose_next_commit_acknowledgement(&self) {
            self.next_transaction
                .store(Self::COMMIT_THEN_INDETERMINATE, Ordering::Relaxed);
        }

        fn make_next_transaction_indeterminate_without_commit(&self) {
            self.next_transaction
                .store(Self::INDETERMINATE_WITHOUT_COMMIT, Ordering::Relaxed);
        }
    }

    impl EventStore for FaultStore {
        type Error = &'static str;

        fn read(&self) -> Result<EventsSnapshot, Self::Error> {
            if self.fail_next_read.swap(false, Ordering::Relaxed) {
                return Err("injected read failure");
            }
            Ok(self.state.read().unwrap().clone())
        }

        fn transact<T>(
            &self,
            decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
        ) -> Result<T, EventStoreTransactionError<Self::Error>> {
            let outcome = self.next_transaction.swap(Self::COMMIT, Ordering::Relaxed);
            match outcome {
                Self::NOT_COMMITTED => {
                    return Err(EventStoreTransactionError::NotCommitted(
                        "injected known noncommit",
                    ));
                }
                Self::COMMIT
                | Self::COMMIT_THEN_INDETERMINATE
                | Self::INDETERMINATE_WITHOUT_COMMIT => {}
                _ => unreachable!("invalid fault outcome"),
            }
            let mut state = self.state.write().unwrap();
            match decide(&state) {
                EventStoreDecision::Commit { mutation, output } => {
                    if outcome == Self::INDETERMINATE_WITHOUT_COMMIT {
                        return Err(EventStoreTransactionError::Indeterminate(
                            "injected indeterminate noncommit",
                        ));
                    }
                    *state = (*mutation).into_snapshot();
                    if self
                        .fail_read_after_next_commit
                        .swap(false, Ordering::Relaxed)
                    {
                        self.fail_next_read.store(true, Ordering::Relaxed);
                    }
                    if outcome == Self::COMMIT_THEN_INDETERMINATE {
                        Err(EventStoreTransactionError::Indeterminate(
                            "injected lost commit acknowledgement",
                        ))
                    } else {
                        Ok(output)
                    }
                }
                EventStoreDecision::NoChange(output) => Ok(output),
            }
        }
    }

    #[tokio::test]
    async fn expiry_index_orders_equal_deadlines_and_due_selection_consumes_its_prefix() {
        let events = Events::with_clock(
            TestStore::default(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let keys = Keys::generate();
        let expiring = |at: u64, content: &str, expiration: u64| {
            EventBuilder::new(Kind::TextNote, content)
                .tag(Tag::parse(["expiration", &expiration.to_string()]).unwrap())
                .custom_created_at(Timestamp::from_secs(at))
                .finalize(&keys)
                .unwrap()
        };
        let first_at_120 = expiring(101, "first at 120", 120);
        let at_110 = expiring(102, "at 110", 110);
        let second_at_120 = expiring(103, "second at 120", 120);
        for event in [&first_at_120, &at_110, &second_at_120] {
            events.accept(event.clone(), None).unwrap();
        }

        let snapshot = events.current().unwrap();
        let mut ids_at_120 = [first_at_120.id, second_at_120.id];
        ids_at_120.sort();
        assert_eq!(
            snapshot
                .expiration_index
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![
                (Timestamp::from_secs(110), at_110.id),
                (Timestamp::from_secs(120), ids_at_120[0]),
                (Timestamp::from_secs(120), ids_at_120[1]),
            ]
        );
        assert_eq!(
            snapshot.earliest_expiration(),
            Some(Timestamp::from_secs(110))
        );

        let EventStoreDecision::Commit { mutation, .. } =
            decide_expire(&snapshot, Timestamp::from_secs(119))
        else {
            panic!("the ordered due prefix must commit");
        };
        let after_first_deadline = mutation.into_snapshot();
        assert_eq!(
            after_first_deadline
                .expiration_index
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![
                (Timestamp::from_secs(120), ids_at_120[0]),
                (Timestamp::from_secs(120), ids_at_120[1]),
            ]
        );
        assert_eq!(
            after_first_deadline.earliest_expiration(),
            Some(Timestamp::from_secs(120))
        );

        let EventStoreDecision::Commit { mutation, .. } =
            decide_expire(&after_first_deadline, Timestamp::from_secs(120))
        else {
            panic!("equal-deadline ids must be consumed together");
        };
        let after_equal_deadline = mutation.into_snapshot();
        assert!(after_equal_deadline.expiration_index.is_empty());
        assert_eq!(after_equal_deadline.earliest_expiration(), None);
    }

    #[tokio::test]
    async fn known_identical_bytes_skip_verification() {
        let events = Events::with_clock(
            TestStore::default(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "once")
            .custom_created_at(Timestamp::from_secs(10))
            .finalize(&keys)
            .unwrap();
        events.accept(event.clone(), None).unwrap();
        assert_eq!(
            events.inner.verification_attempts.load(Ordering::Relaxed),
            1
        );
        events.accept(event, None).unwrap();
        assert_eq!(
            events.inner.verification_attempts.load(Ordering::Relaxed),
            1
        );
    }

    #[tokio::test]
    async fn same_event_id_with_a_fresh_valid_signature_is_an_idempotent_accept() {
        let events = Events::with_clock(
            TestStore::default(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let keys = Keys::generate();
        let builder =
            EventBuilder::new(Kind::TextNote, "once").custom_created_at(Timestamp::from_secs(10));
        let first = builder.clone().finalize(&keys).unwrap();
        let retry = builder.finalize(&keys).unwrap();

        assert_eq!(first.id, retry.id);
        assert_ne!(first.sig, retry.sig);
        events.accept(first, None).unwrap();
        events.accept(retry, None).unwrap();
        assert_eq!(events.current().unwrap().accepted_len(), 1);
    }

    #[test]
    fn read_and_known_noncommit_failures_leave_events_without_a_new_level() {
        let store = FaultStore::default();
        let events =
            Events::with_clock(store.clone(), ManualClock::new(Timestamp::from_secs(100))).unwrap();
        let changes = events.subscribe_changes();

        store.fail_next_read();
        assert!(matches!(events.current(), Err("injected read failure")));

        store.reject_next_transaction();
        let event = EventBuilder::new(Kind::TextNote, "known noncommit")
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            events.accept(event, None),
            Err(AcceptanceError::Store("injected known noncommit"))
        ));
        assert_eq!(events.current().unwrap().revision(), Revision::INITIAL);
        assert!(!changes.has_changed().unwrap());
    }

    #[tokio::test]
    async fn successful_accept_uses_installed_effects_without_a_post_commit_read() {
        let store = FaultStore::default();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let mut changes = events.subscribe_changes();
        let event = EventBuilder::new(Kind::TextNote, "post-commit effects")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();

        store.fail_read_after_next_commit();
        let accepted = events.accept(event.clone(), None).unwrap();

        assert_eq!(accepted.event().id, event.id);
        assert!(changes.has_changed().unwrap());
        assert!(matches!(events.current(), Err("injected read failure")));
        assert!(events.current().unwrap().record(&event.id).is_some());
        assert_eq!(changes.borrow_and_update().get(), 1);

        clock.set(Timestamp::from_secs(101));
        expect_observed_change(&mut changes).await;
        assert_eq!(changes.borrow_and_update().get(), 2);
        assert_eq!(events.current().unwrap().visible_len(), 0);
    }

    #[test]
    fn indeterminate_commit_reconciles_the_durable_level_without_claiming_acceptance() {
        let store = FaultStore::default();
        let events =
            Events::with_clock(store.clone(), ManualClock::new(Timestamp::from_secs(100))).unwrap();
        let changes = events.subscribe_changes();
        let event = EventBuilder::new(Kind::TextNote, "lost acknowledgement")
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();

        store.lose_next_commit_acknowledgement();
        assert!(matches!(
            events.accept(event.clone(), None),
            Err(AcceptanceError::Indeterminate(
                "injected lost commit acknowledgement"
            ))
        ));
        assert!(events.current().unwrap().record(&event.id).is_some());
        assert!(changes.has_changed().unwrap());
        assert_eq!(events.condition(), EventsCondition::Running);
    }

    #[tokio::test]
    async fn autonomous_indeterminate_expiry_reconciles_the_committed_revision() {
        let store = FaultStore::default();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let event = EventBuilder::new(Kind::TextNote, "autonomous indeterminate expiry")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();
        events.accept(event, None).unwrap();
        let changes = events.subscribe_changes();
        let mut conditions = events.subscribe_condition();

        store.lose_next_commit_acknowledgement();
        clock.set(Timestamp::from_secs(101));
        expect_observed_change(&mut conditions).await;

        assert_eq!(
            *conditions.borrow_and_update(),
            EventsCondition::ExpiryBlocked
        );
        assert_eq!(events.current().unwrap().visible_len(), 0);
        assert!(changes.has_changed().unwrap());
    }

    #[tokio::test]
    async fn recovery_error_reports_an_older_unpublished_revision_without_restarting_expiry() {
        let store = FaultStore::default();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let changes = events.subscribe_changes();
        let event = EventBuilder::new(Kind::TextNote, "missed acceptance revision")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();

        store.lose_next_commit_acknowledgement();
        store.fail_read_after_next_commit();
        assert!(matches!(
            events.accept(event, None),
            Err(AcceptanceError::Indeterminate(
                "injected lost commit acknowledgement"
            ))
        ));
        assert_eq!(events.condition(), EventsCondition::ExpiryBlocked);
        assert!(!changes.has_changed().unwrap());

        clock.set(Timestamp::from_secs(101));
        store.make_next_transaction_indeterminate_without_commit();
        assert!(matches!(
            events.recover_expiry(),
            Err(ExpiryRecoveryError::Indeterminate(
                "injected indeterminate noncommit"
            ))
        ));

        assert!(changes.has_changed().unwrap());
        let current = events.current().unwrap();
        assert_eq!(current.revision().get(), 1);
        assert_eq!(current.visible_len(), 1);
        assert_eq!(events.condition(), EventsCondition::ExpiryBlocked);
    }

    #[tokio::test]
    async fn recovery_reconciles_its_indeterminate_expiry_commit() {
        let store = FaultStore::default();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let event = EventBuilder::new(Kind::TextNote, "recovery indeterminate expiry")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();
        events.accept(event, None).unwrap();
        let changes = events.subscribe_changes();
        let mut conditions = events.subscribe_condition();
        store.reject_next_transaction();
        clock.set(Timestamp::from_secs(101));
        expect_observed_change(&mut conditions).await;
        assert_eq!(
            *conditions.borrow_and_update(),
            EventsCondition::ExpiryBlocked
        );

        store.lose_next_commit_acknowledgement();
        assert!(matches!(
            events.recover_expiry(),
            Err(ExpiryRecoveryError::Indeterminate(
                "injected lost commit acknowledgement"
            ))
        ));

        assert_eq!(events.condition(), EventsCondition::ExpiryBlocked);
        assert_eq!(events.current().unwrap().visible_len(), 0);
        assert!(changes.has_changed().unwrap());
    }

    #[tokio::test]
    async fn noop_recovery_publishes_a_revision_missed_when_reconciliation_read_failed() {
        let store = FaultStore::default();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let event = EventBuilder::new(Kind::TextNote, "missed expiry revision")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();
        events.accept(event, None).unwrap();
        let changes = events.subscribe_changes();
        let mut conditions = events.subscribe_condition();

        store.lose_next_commit_acknowledgement();
        store.fail_read_after_next_commit();
        clock.set(Timestamp::from_secs(101));
        expect_observed_change(&mut conditions).await;

        assert_eq!(
            *conditions.borrow_and_update(),
            EventsCondition::ExpiryBlocked
        );
        assert_eq!(events.current().unwrap().visible_len(), 0);
        assert!(!changes.has_changed().unwrap());

        events.recover_expiry().unwrap();

        assert_eq!(events.condition(), EventsCondition::Running);
        assert!(changes.has_changed().unwrap());
    }

    #[tokio::test]
    async fn expiry_failure_blocks_without_retry_until_explicit_recovery() {
        let store = ExpiryFailingStore::default();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let keys = Keys::generate();
        let expiring = EventBuilder::new(Kind::TextNote, "expires")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&keys)
            .unwrap();
        events.accept(expiring.clone(), None).unwrap();
        store.fail_next_transaction.store(true, Ordering::Relaxed);
        tokio::task::yield_now().await;
        clock.set(Timestamp::from_secs(101));
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;

        assert_eq!(events.condition(), EventsCondition::ExpiryBlocked);
        assert_eq!(events.current().unwrap().visible_len(), 1);
        assert!(matches!(
            events.accept(expiring.clone(), None),
            Err(AcceptanceError::ExpiryBlocked)
        ));
        events.recover_expiry().unwrap();
        assert_eq!(events.condition(), EventsCondition::Running);
        assert_eq!(events.current().unwrap().visible_len(), 0);
    }

    type WaitCallback = Arc<dyn Fn() + Send + Sync>;

    struct WaitDrop {
        _sender: tokio::sync::oneshot::Sender<()>,
    }

    #[derive(Clone)]
    struct ObservedWaitClock {
        waits: tokio::sync::mpsc::UnboundedSender<(Timestamp, tokio::sync::oneshot::Receiver<()>)>,
    }
    impl Clock for ObservedWaitClock {
        fn now(&self) -> Timestamp {
            Timestamp::from_secs(100)
        }
        fn wait_until(
            &self,
            deadline: Timestamp,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
            let (dropped, drop_witness) = tokio::sync::oneshot::channel();
            self.waits.send((deadline, drop_witness)).unwrap();
            let retained = WaitDrop { _sender: dropped };
            Box::pin(async move {
                let _retained = retained;
                std::future::pending::<()>().await;
            })
        }
    }

    #[tokio::test]
    async fn replaced_expiry_waits_and_shutdown_release_their_actual_futures() {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            let (waits, mut observed) = tokio::sync::mpsc::unbounded_channel();
            let events =
                Events::with_clock(TestStore::default(), ObservedWaitClock { waits }).unwrap();
            let make = |deadline: &str| {
                EventBuilder::new(Kind::TextNote, deadline)
                    .tag(Tag::parse(["expiration", deadline]).unwrap())
                    .custom_created_at(Timestamp::from_secs(100))
                    .finalize(&Keys::generate())
                    .unwrap()
            };
            events.accept(make("200"), None).unwrap();
            let (first_deadline, first_drop) = observed.recv().await.unwrap();
            assert_eq!(first_deadline, Timestamp::from_secs(200));
            events.accept(make("150"), None).unwrap();
            let (next_deadline, mut next_drop) = observed.recv().await.unwrap();
            assert_eq!(next_deadline, Timestamp::from_secs(150));
            assert!(first_drop.await.is_err(), "replaced wait was not dropped");
            let snapshot = events.current().unwrap();
            let closed = events.shutdown();
            assert_eq!(events.condition(), EventsCondition::Closed);
            assert!(matches!(
                events.accept(make("300"), None),
                Err(AcceptanceError::Closed)
            ));
            assert!(matches!(
                events.recover_expiry(),
                Err(ExpiryRecoveryError::Closed)
            ));
            drop(events);
            closed.await;
            assert!(
                matches!(
                    next_drop.try_recv(),
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed)
                ),
                "shutdown returned before wait destruction"
            );
            assert_eq!(snapshot.visible_len(), 2);
        })
        .await
        .expect("expiry teardown did not complete");
    }

    #[derive(Clone)]
    struct ReenteringWaitClock {
        callback: Arc<Mutex<Option<WaitCallback>>>,
        armed: Arc<AtomicBool>,
    }

    impl Clock for ReenteringWaitClock {
        fn now(&self) -> Timestamp {
            Timestamp::from_secs(100)
        }

        fn wait_until(
            &self,
            _deadline: Timestamp,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
            if self.armed.swap(false, Ordering::SeqCst) {
                let callback = self.callback.lock().unwrap().clone().unwrap();
                callback();
            }
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn clock_wait_registration_can_reenter_events_after_transition_installation() {
        let callback = Arc::new(Mutex::new(None));
        let clock = ReenteringWaitClock {
            callback: Arc::clone(&callback),
            armed: Arc::new(AtomicBool::new(true)),
        };
        let events = Events::with_clock(TestStore::default(), clock).unwrap();
        let holder = Arc::new(Mutex::new(Some(events.clone())));
        let weak_holder = Arc::downgrade(&holder);
        let nested = EventBuilder::new(Kind::TextNote, "nested during wait registration")
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();
        *callback.lock().unwrap() = Some(Arc::new(move || {
            let events = weak_holder
                .upgrade()
                .unwrap()
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .clone();
            events.accept(nested.clone(), None).unwrap();
        }));
        let expiring = EventBuilder::new(Kind::TextNote, "register expiry")
            .tag(Tag::parse(["expiration", "101"]).unwrap())
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&Keys::generate())
            .unwrap();

        events.accept(expiring, None).unwrap();

        assert_eq!(events.current().unwrap().accepted_len(), 2);
        holder.lock().unwrap().take();
    }
}
