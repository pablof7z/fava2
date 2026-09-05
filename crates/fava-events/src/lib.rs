//! Accepted Nostr event ownership and its storage boundary.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use nostr::prelude::{Event, EventId, Filter, Kind, PublicKey, Timestamp};
pub use nostr::types::RelayUrl;
use tokio::sync::watch;

/// A monotonically increasing committed Events revision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl Revision {
    pub const INITIAL: Self = Self(0);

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
    pub fn event(&self) -> &Event {
        &self.event
    }

    pub fn event_arc(&self) -> Arc<Event> {
        Arc::clone(&self.event)
    }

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
    pub fn revision(&self) -> Revision {
        self.revision
    }

    pub fn accepted_len(&self) -> usize {
        self.events.len()
    }

    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    pub fn record(&self, id: &EventId) -> Option<EventRecord> {
        self.events.get(id).map(|stored| stored.record.clone())
    }

    pub fn winner(&self, coordinate: &EventCoordinate) -> Option<EventId> {
        self.winners.get(coordinate).copied()
    }

    pub fn earliest_expiration(&self) -> Option<Timestamp> {
        self.expiration_index
            .first()
            .map(|(expiration, _)| *expiration)
    }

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

/// Required two-door storage boundary beneath Events.
pub trait EventStore: Clone + Send + Sync + 'static {
    type Error: Send + Sync + 'static;

    fn read(&self) -> Result<EventsSnapshot, Self::Error>;

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, Self::Error>;
}

/// Absolute wall clock and wait boundary owned by Events, never EventStore.
pub trait Clock: Clone + Send + Sync + 'static {
    fn now(&self) -> Timestamp;

    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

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
    pub fn new(initial: Timestamp) -> Self {
        let (sender, _) = watch::channel(initial);
        Self { sender }
    }

    pub fn set(&self, now: Timestamp) {
        self.sender.send_replace(now);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        *self.sender.borrow()
    }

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

#[derive(Debug, PartialEq, Eq)]
pub enum AcceptanceError<E> {
    BadId,
    BadSignature,
    Store(E),
}

struct EventsInner<S: EventStore, C: Clock> {
    store: S,
    clock: C,
    transition: Mutex<()>,
    signal: watch::Sender<Revision>,
    expiry: Mutex<ExpiryWait>,
    #[cfg(test)]
    verification_attempts: AtomicU64,
}

#[derive(Debug, Default)]
struct ExpiryWait {
    generation: u64,
    deadline: Option<Timestamp>,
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
    pub fn new(store: S) -> Result<Self, S::Error> {
        Self::with_clock(store, SystemClock)
    }
}

impl<S: EventStore, C: Clock> Events<S, C> {
    pub fn with_clock(store: S, clock: C) -> Result<Self, S::Error> {
        let initial = store.read()?;
        let (signal, _) = watch::channel(initial.revision());
        let events = Self {
            inner: Arc::new(EventsInner {
                store,
                clock,
                transition: Mutex::new(()),
                signal,
                expiry: Mutex::new(ExpiryWait::default()),
                #[cfg(test)]
                verification_attempts: AtomicU64::new(0),
            }),
        };
        events.refresh_expiry(false)?;
        Ok(events)
    }

    pub fn current(&self) -> Result<EventsSnapshot, S::Error> {
        self.inner.store.read()
    }

    pub fn subscribe_changes(&self) -> watch::Receiver<Revision> {
        self.inner.signal.subscribe()
    }

    pub fn changes_since(&self, revision: Revision) -> Result<ChangesSince, S::Error> {
        Ok(self.inner.store.read()?.changes_since(revision))
    }

    pub fn accept(
        &self,
        event: Event,
        source: Option<RelayUrl>,
    ) -> Result<EventRecord, AcceptanceError<S::Error>> {
        let _transition = self.inner.transition.lock().expect("Events lock poisoned");
        let before = self.inner.store.read().map_err(AcceptanceError::Store)?;
        if let Some(existing) = before.record(&event.id) {
            if existing.event() != &event {
                return Err(AcceptanceError::BadId);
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
        let accepted = self
            .inner
            .store
            .transact(|current| decide_accept(current, event, source, now))
            .map_err(AcceptanceError::Store)?;
        let revision = self
            .inner
            .store
            .read()
            .map_err(AcceptanceError::Store)?
            .revision();
        if revision > before.revision() {
            self.inner.signal.send_replace(revision);
            self.refresh_expiry(false).map_err(AcceptanceError::Store)?;
        }
        Ok(accepted)
    }

    fn refresh_expiry(&self, force: bool) -> Result<(), S::Error> {
        let deadline = self.inner.store.read()?.earliest_expiration();
        let generation = {
            let mut expiry = self.inner.expiry.lock().expect("expiry lock poisoned");
            if !force && expiry.deadline == deadline {
                return Ok(());
            }
            expiry.generation += 1;
            expiry.deadline = deadline;
            expiry.generation
        };
        let Some(deadline) = deadline else {
            return Ok(());
        };
        let weak = Arc::downgrade(&self.inner);
        let wait = self.inner.clock.wait_until(deadline);
        tokio::spawn(async move {
            wait.await;
            if let Some(inner) = weak.upgrade() {
                let events = Events { inner };
                events.complete_expiry(generation, deadline);
            }
        });
        Ok(())
    }

    fn complete_expiry(&self, generation: u64, deadline: Timestamp) {
        let _transition = self.inner.transition.lock().expect("Events lock poisoned");
        {
            let mut expiry = self.inner.expiry.lock().expect("expiry lock poisoned");
            if expiry.generation != generation || expiry.deadline != Some(deadline) {
                return;
            }
            expiry.deadline = None;
        }
        let before = match self.inner.store.read() {
            Ok(snapshot) => snapshot,
            Err(_) => return,
        };
        let now = self.inner.clock.now();
        if self
            .inner
            .store
            .transact(|current| decide_expire(current, now))
            .is_err()
        {
            return;
        }
        let after = match self.inner.store.read() {
            Ok(snapshot) => snapshot,
            Err(_) => return,
        };
        if after.revision() > before.revision() {
            self.inner.signal.send_replace(after.revision());
        }
        let _ = self.refresh_expiry(true);
    }
}

fn decide_accept(
    current: &EventsSnapshot,
    event: Event,
    source: Option<RelayUrl>,
    now: Timestamp,
) -> EventStoreDecision<EventRecord> {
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
    commit_snapshot(next, affected_ids, affected_coordinates, event.id)
}

fn decide_expire(current: &EventsSnapshot, now: Timestamp) -> EventStoreDecision<()> {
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
        return EventStoreDecision::NoChange(());
    }
    for key in due {
        next.expiration_index.remove(&key);
    }
    rebuild_indexes(&mut next);
    affected_ids.extend(old_visible.symmetric_difference(&next.visible).copied());
    finish_commit(&mut next, affected_ids, affected_coordinates);
    EventStoreDecision::Commit {
        mutation: Box::new(EventStoreMutation::new(next)),
        output: (),
    }
}

fn commit_snapshot(
    mut next: EventsSnapshot,
    affected_ids: BTreeSet<EventId>,
    affected_coordinates: BTreeSet<EventCoordinate>,
    output_id: EventId,
) -> EventStoreDecision<EventRecord> {
    finish_commit(&mut next, affected_ids, affected_coordinates);
    let output = next.events[&output_id].record.clone();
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
    use std::sync::{Arc, RwLock};

    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

    use super::*;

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
        ) -> Result<T, Self::Error> {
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
}
