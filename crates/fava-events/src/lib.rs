//! Shared event interpretation with background input processing.
#![doc = include_str!("../README.md")]

use fava_event_model::rules::{self, AdmissionOutcome, VerifyTrust};
use fava_event_model::{
    DeletionTarget, EventCallback, EventChange, EventChangeCallback, EventContinuation, EventInput,
    EventIntentionCallback, EventStopCallback, EventWithRelays, expired,
};
pub use fava_event_store::CacheError;
use fava_event_store::{EventCache, resolve_deletions};
use fava_primitives::{Coordinate, Event, EventId, FilterSnapshot, RelayUrl, Timestamp};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::time::Duration;

mod verify;

/// Decides which event is current for a coordinate and reports NIP-09 deletion and
/// NIP-40 expiration. `FavaEvents` is cheap to `Clone`: every clone shares the
/// same cache, change callback and background processing worker.
#[derive(Clone)]
pub struct FavaEvents {
    inner: Arc<Inner>,
}
struct Inner {
    cache: Arc<dyn EventCache>,
    input: mpsc::Sender<Input>,
    output: Arc<OnceLock<EventChangeCallback>>,
    interner: Arc<Interner>,
}

/// Maps each event ID to its one live copy. Holds no event alive: an entry whose last
/// holder dropped it is dead and swept once the map has doubled.
#[derive(Default)]
struct Interner {
    events: Mutex<(HashMap<EventId, Weak<Event>>, usize)>,
}
impl Interner {
    const SWEEP_FLOOR: usize = 1024;

    /// The live copy of `event`, or `event` itself when none is alive. A signed copy replaces
    /// a live unsigned one.
    fn intern(&self, event: &Arc<Event>) -> Arc<Event> {
        let mut guard = self.events.lock().expect("interner lock poisoned");
        let (map, swept) = &mut *guard;
        if let Some(live) = map.get(&event.id).and_then(Weak::upgrade)
            && (live.sig.is_some() || event.sig.is_none())
        {
            return live;
        }
        if map.len() >= (*swept).max(Self::SWEEP_FLOOR) * 2 {
            map.retain(|_, weak| weak.strong_count() > 0);
            *swept = map.len();
        }
        map.insert(event.id, Arc::downgrade(event));
        Arc::clone(event)
    }
    fn get(&self, id: &EventId) -> Option<Arc<Event>> {
        let guard = self.events.lock().expect("interner lock poisoned");
        guard.0.get(id).and_then(Weak::upgrade)
    }
    fn record(&self, record: EventWithRelays) -> EventWithRelays {
        let event = self.intern(&record.event);
        if Arc::ptr_eq(&event, &record.event) {
            record
        } else {
            EventWithRelays {
                event,
                relays: record.relays,
            }
        }
    }
}

enum Input {
    Record(EventWithRelays, VerifyTrust, Option<EventContinuation>),
    Settled(Box<dyn FnOnce() + Send>),
    Stopped(EventId),
    Intended(EventId, BTreeSet<RelayUrl>),
    Expirations(Vec<(EventId, Timestamp)>),
}
struct Worker {
    cache: Arc<dyn EventCache>,
    output: Arc<OnceLock<EventChangeCallback>>,
    interner: Arc<Interner>,
    deadlines: BTreeMap<Timestamp, BTreeSet<EventId>>,
    displaced: HashMap<Coordinate, EventWithRelays>,
}

impl FavaEvents {
    /// Installs the cache once, then starts one worker for incoming records and expiry
    /// deadlines. Resolved changes reach the callback installed by [`FavaEvents::on_change`].
    pub fn new(cache: Arc<dyn EventCache>) -> Self {
        let (input, receiver) = mpsc::channel();
        let output = Arc::new(OnceLock::new());
        let interner = Arc::new(Interner::default());
        let worker = Worker {
            cache: Arc::clone(&cache),
            output: Arc::clone(&output),
            interner: Arc::clone(&interner),
            deadlines: BTreeMap::new(),
            displaced: HashMap::new(),
        };
        let inner = Arc::new(Inner {
            cache,
            input,
            output,
            interner,
        });
        std::thread::spawn(move || worker.run(receiver));
        Self { inner }
    }

    /// Installs the callback that receives every resolved change, once for all clones.
    /// Calls it on the worker, in order. Panics when a callback is already installed.
    pub fn on_change(&self, callback: EventChangeCallback) {
        assert!(
            self.inner.output.set(callback).is_ok(),
            "FavaEvents already has a change callback"
        );
    }

    /// Queues an untrusted arrival without waiting for cache work or the output callback.
    /// Always verifies the event ID and signature even when `record.relays` is empty.
    pub fn accept(&self, record: EventWithRelays) {
        self.inner
            .send(Input::Record(record, VerifyTrust::Untrusted, None));
    }

    /// Queues a trusted local arrival (such as an unsigned app draft) without waiting for cache
    /// work or the output callback.
    pub fn accept_local(&self, record: EventWithRelays) {
        self.inner
            .send(Input::Record(record, VerifyTrust::TrustedLocal, None));
    }

    /// Supplies the untrusted event input callback to producers. Always verifies arrivals. The
    /// callback retains processing state independently of this handle.
    pub fn event_callback(&self) -> EventCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |record| inner.send(Input::Record(record, VerifyTrust::Untrusted, None)))
    }

    /// Supplies the trusted-local event input callback (for local publication drafts that may be
    /// unsigned). Retains processing state independently of this handle.
    pub fn local_event_callback(&self) -> EventCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |record| inner.send(Input::Record(record, VerifyTrust::TrustedLocal, None)))
    }

    /// Supplies a producer whose facts must follow its events: `record` takes an optional
    /// continuation that the worker runs after handling the arrival, with the verified event or
    /// `None` when it was rejected, deleted or expired; `settled` runs its task on the worker
    /// after every arrival queued before the call has been delivered or rejected.
    pub fn input(&self) -> EventInput {
        let record_inner = Arc::clone(&self.inner);
        let inner = Arc::clone(&self.inner);
        EventInput {
            record: Arc::new(move |record, then| {
                record_inner.send(Input::Record(record, VerifyTrust::Untrusted, then))
            }),
            settled: Arc::new(move |task| inner.send(Input::Settled(task))),
        }
    }

    /// Supplies the same stop input to every producer: the app stopped publishing this event.
    /// Applied in order with the arrivals. An event no relay has accepted or shown is removed.
    pub fn stop_callback(&self) -> EventStopCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |id| inner.send(Input::Stopped(id)))
    }

    /// Supplies current publication intentions, in the same order as arriving events and stops.
    pub fn intention_callback(&self) -> EventIntentionCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |id, relays| inner.send(Input::Intended(id, relays)))
    }

    /// The cache's query: matching current events, newest first. The cache owns version
    /// selection, limits (500 for a filter without one), relay admission and expiry, so the
    /// answer can be shorter than a filter's limit. The returned events' expiry deadlines are
    /// scheduled.
    pub fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        let records = self.inner.cache.query(filters, admitted_relays)?;
        let expirations = expirations(&records);
        if !expirations.is_empty() {
            self.inner.send(Input::Expirations(expirations));
        }
        Ok(records
            .into_iter()
            .map(|record| self.inner.interner.record(record))
            .collect())
    }

    /// The event with this ID if any holder (an observation's app, the cache, a publication)
    /// still has it alive. This is the same copy that delivery and `query` hand out.
    pub fn event(&self, id: &EventId) -> Option<Arc<Event>> {
        self.inner.interner.get(id)
    }
}

impl Inner {
    fn send(&self, input: Input) {
        self.input.send(input).expect("fava-events worker stopped");
    }
}

impl Worker {
    fn run(mut self, receiver: mpsc::Receiver<Input>) {
        loop {
            self.expire(Timestamp::now());
            let input = match self.deadlines.first_key_value().map(|(at, _)| *at) {
                Some(at) => receiver.recv_timeout(Duration::from_secs(
                    at.as_secs().saturating_sub(Timestamp::now().as_secs()),
                )),
                None => receiver
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match input {
                Ok(Input::Record(record, trust, then)) => {
                    let handled = self.accept(record, trust);
                    if let Some(then) = then {
                        then(handled);
                    }
                }
                Ok(Input::Settled(task)) => task(),
                Ok(Input::Stopped(id)) => self.stop(id),
                Ok(Input::Intended(id, relays)) => self.intended(id, relays),
                Ok(Input::Expirations(expirations)) => self.schedule(expirations),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Handles one arrival. Returns the event when it is valid and kept or already held, `None`
    /// when it was rejected, deleted, expired, or blocked by a cache read error.
    fn accept(&mut self, record: EventWithRelays, trust: VerifyTrust) -> Option<Arc<Event>> {
        let id = record.event.id;
        let held = || -> Result<Option<Arc<Event>>, CacheError> {
            if let Some(live) = self.interner.get(&id).filter(|held| held.sig.is_some()) {
                return Ok(Some(live));
            }
            Ok(self
                .cache
                .query(&[FilterSnapshot::new().id(id)], None)?
                .into_iter()
                .next()
                .map(|held| held.event))
        };
        let Ok(Ok(record)) = verify::verify_event(record, trust, held) else {
            return None;
        };
        let record = self.interner.record(record);
        let event = &record.event;
        let coordinate = event.coordinate();
        let state = match &coordinate {
            Some(coord) => match self.cache.latest(coord) {
                Ok(state) => Some(state),
                Err(_) => return None,
            },
            None => None,
        };
        let id_deleted = match self.cache.is_deleted(&event.id, &event.pubkey) {
            Ok(deleted) => deleted,
            Err(_) => return None,
        };
        let superseded = match rules::check_lifecycle_gate(
            event,
            Timestamp::now(),
            false,
            id_deleted,
            state.as_ref(),
        ) {
            Ok(()) | Err(AdmissionOutcome::Duplicate) => false,
            Err(AdmissionOutcome::Superseded) => true,
            Err(_) => return None,
        };
        let mut replaces = Vec::new();
        let mut to_stash: Option<(Coordinate, EventWithRelays)> = None;
        if !superseded
            && let Some(coord) = &coordinate
            && let Some(known) = state.as_ref().and_then(|s| s.latest)
            && rules::supersedes(event, known)
        {
            replaces.push(known.id);
            if record.relays.is_empty() && !self.displaced.contains_key(coord) {
                let Ok(prev) = self
                    .cache
                    .query(&[FilterSnapshot::new().id(known.id)], None)
                else {
                    return None;
                };
                if let Some(v1) = prev.into_iter().next()
                    && !v1.relays.is_empty()
                {
                    to_stash = Some((coord.clone(), v1));
                }
            }
        }
        let mark_deleted = rules::deletion_targets(event);
        let mut deletes: BTreeSet<EventId> = if mark_deleted.is_empty() {
            BTreeSet::new()
        } else {
            match resolve_deletions(self.cache.as_ref(), &mark_deleted) {
                Ok(ids) => ids.into_iter().collect(),
                Err(_) => return None,
            }
        };
        for target in &mark_deleted {
            if let DeletionTarget::Id { id, author } = target
                && self
                    .interner
                    .get(id)
                    .is_some_and(|target| target.pubkey == *author)
            {
                deletes.insert(*id);
            }
        }
        if let Some((coord, v1)) = to_stash {
            self.displaced.insert(coord, v1);
        }
        if !superseded
            && !record.relays.is_empty()
            && let Some(coord) = &coordinate
        {
            self.displaced.remove(coord);
        }
        self.schedule(expirations(std::slice::from_ref(&record)));
        let change = EventChange {
            event: Some(record.clone()),
            superseded,
            replaces,
            deletes: deletes.into_iter().collect(),
            mark_deleted,
            ..Default::default()
        };
        let event = Arc::clone(&record.event);
        if !change.superseded {
            self.cache.write(std::slice::from_ref(&change));
        }
        self.emit(change);
        Some(event)
    }

    /// Undoes an unpublished event. An event any relay has accepted or shown stays: it is a
    /// real event now. Otherwise its row leaves the cache, a deletion's markers go with it, and
    /// a current version restores any confirmed version it displaced during this session.
    fn stop(&mut self, id: EventId) {
        let Ok(records) = self.cache.query(&[FilterSnapshot::new().id(id)], None) else {
            return;
        };
        let Some(held) = records.into_iter().next() else {
            return;
        };
        if !held.relays.is_empty() {
            return;
        }
        let event = held.event;
        let coordinate = event.coordinate();
        let mut restored = None;
        let mut pop_displaced = false;
        if let Some(coord) = &coordinate {
            let Ok(state) = self.cache.latest(coord) else {
                return;
            };
            if state.latest.is_some_and(|rank| rank.id == id) {
                pop_displaced = true;
                if let Some(v1) = self.displaced.get(coord) {
                    let Ok(deleted) = self.cache.is_deleted(&v1.id(), &v1.event.pubkey) else {
                        return;
                    };
                    let now = Timestamp::now();
                    if !deleted
                        && state
                            .deleted_before
                            .is_none_or(|cutoff| v1.event.created_at > cutoff)
                        && !expired(&v1.event, now)
                    {
                        restored = Some(v1.clone());
                    }
                }
            }
        }
        if pop_displaced && let Some(coord) = &coordinate {
            self.displaced.remove(coord);
        }
        let unmark = rules::deletion_targets(&event);
        self.cache.stop(&event, &unmark);
        let restored = restored.map(|version| self.interner.record(version));
        if let Some(version) = &restored {
            self.schedule(expirations(std::slice::from_ref(version)));
            self.cache.write(&[EventChange {
                event: Some(version.clone()),
                ..Default::default()
            }]);
        }
        self.emit(EventChange {
            event: restored,
            deletes: vec![id],
            ..Default::default()
        });
    }

    fn intended(&mut self, id: EventId, relays: BTreeSet<RelayUrl>) {
        if self.cache.intended_relays(&id) == relays {
            return;
        }
        self.cache.set_intended_relays(id, relays);
        let Ok(records) = self.cache.query(&[FilterSnapshot::new().id(id)], None) else {
            return;
        };
        let record = records.into_iter().next().or_else(|| {
            self.interner.get(&id).map(|event| EventWithRelays {
                event,
                relays: BTreeSet::new(),
            })
        });
        let Some(record) = record else {
            return;
        };
        let event = &record.event;
        let coordinate = match event.coordinate() {
            Some(coordinate) => match self.cache.latest(&coordinate) {
                Ok(state) => Some(state),
                Err(_) => return,
            },
            None => None,
        };
        let Ok(is_deleted) = self.cache.is_deleted(&id, &event.pubkey) else {
            return;
        };
        if expired(event, Timestamp::now())
            || is_deleted
            || coordinate
                .as_ref()
                .and_then(|state| state.deleted_before)
                .is_some_and(|cutoff| event.created_at <= cutoff)
        {
            return;
        }
        let superseded = coordinate
            .and_then(|state| state.latest)
            .is_some_and(|rank| rank.id != id);
        self.emit(EventChange {
            event: Some(record),
            superseded,
            intended_relays_changed: true,
            ..Default::default()
        });
    }

    fn emit(&self, mut change: EventChange) {
        if let Some(record) = &change.event {
            change.intended_relays = self.cache.intended_relays(&record.id());
        }
        if let Some(output) = self.output.get() {
            output(change);
        }
    }

    fn schedule(&mut self, expirations: Vec<(EventId, Timestamp)>) {
        for (id, at) in expirations {
            self.deadlines.entry(at).or_default().insert(id);
        }
    }

    fn expire(&mut self, now: Timestamp) {
        let mut deletes = BTreeSet::new();
        while self
            .deadlines
            .first_key_value()
            .is_some_and(|(at, _)| *at <= now)
        {
            let (_, ids) = self.deadlines.pop_first().unwrap();
            deletes.extend(ids);
        }
        if !deletes.is_empty() {
            let change = EventChange {
                deletes: deletes.into_iter().collect(),
                ..Default::default()
            };
            self.cache.write(std::slice::from_ref(&change));
            self.emit(change);
        }
    }
}

fn expirations(records: &[EventWithRelays]) -> Vec<(EventId, Timestamp)> {
    records
        .iter()
        .filter_map(|record| {
            record.event.tags.expiration().map(|at| {
                (
                    record.id(),
                    Timestamp::from_secs(at.as_secs().saturating_add(1)),
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_event_model::CoordinateState;
    use fava_event_store::{EventStore, StoreBackend};
    use fava_event_store_sqlite::SqliteStoreBackend;
    use fava_primitives::{
        Coordinate, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE, PublicKey, Tag,
    };
    use fava_test_support::TestAccount;
    use std::sync::Mutex;

    fn wrap(event: Event) -> EventWithRelays {
        EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        }
    }
    async fn built(account: &TestAccount, builder: EventBuilder) -> Event {
        account
            .sign(builder.finalize(account.public_key()).unwrap())
            .await
    }
    async fn record(account: &TestAccount, at: u64, tags: Vec<Tag>) -> EventWithRelays {
        wrap(
            built(
                account,
                EventBuilder::new()
                    .kind(KIND_METADATA)
                    .set_content("profile")
                    .add_tags(tags)
                    .created_at(Timestamp::from_secs(at)),
            )
            .await,
        )
    }
    async fn deletion_at(account: &TestAccount, at: u64, tags: Vec<Tag>) -> Event {
        built(
            account,
            EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .add_tags(tags)
                .created_at(Timestamp::from_secs(at)),
        )
        .await
    }
    fn change_of(record: &EventWithRelays) -> EventChange {
        EventChange {
            event: Some(record.clone()),
            ..Default::default()
        }
    }
    fn owner(backend: SqliteStoreBackend) -> (FavaEvents, mpsc::Receiver<EventChange>) {
        let cache = Arc::new(EventStore::new(backend));
        let (sender, receiver) = mpsc::channel();
        let events = FavaEvents::new(cache);
        events.on_change(Arc::new(move |change| {
            sender.send(change).unwrap();
        }));
        (events, receiver)
    }

    struct GatedCache {
        cache: Arc<dyn EventCache>,
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }

    impl EventCache for GatedCache {
        fn query(
            &self,
            filters: &[FilterSnapshot],
            admitted: Option<&BTreeSet<RelayUrl>>,
        ) -> Result<Vec<EventWithRelays>, CacheError> {
            self.cache.query(filters, admitted)
        }

        fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            self.cache.latest(coordinate)
        }

        fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
            self.cache.is_deleted(id, author)
        }

        fn count(&self) -> Result<u64, CacheError> {
            self.cache.count()
        }

        fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
            self.cache.set_intended_relays(id, relays);
        }
        fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
            self.cache.intended_relays(id)
        }

        fn write(&self, change: &[EventChange]) {
            self.cache.write(change);
        }

        fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
            self.cache.stop(stopped, unmark);
        }

        fn flush(&self) {
            self.cache.flush();
        }
    }

    #[tokio::test]
    async fn producers_return_while_cache_work_is_blocked_and_arrivals_stay_ordered() {
        let (entered, reading) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (output, changes) = mpsc::channel();
        let events = FavaEvents::new(Arc::new(GatedCache {
            cache: Arc::new(EventStore::new(
                SqliteStoreBackend::open(":memory:").unwrap(),
            )),
            entered,
            release: Mutex::new(gate),
        }));
        events.on_change(Arc::new(move |change| output.send(change).unwrap()));
        let author = TestAccount::new("author");
        let first = record(&author, 1, vec![]).await;
        let second = record(&author, 2, vec![]).await;
        let (returned, finished) = mpsc::channel();
        let producer = std::thread::spawn({
            let events = events.clone();
            let first = first.clone();
            let second = second.clone();
            move || {
                events.accept(first);
                events.event_callback()(second);
                returned.send(()).unwrap();
            }
        });
        reading.recv_timeout(Duration::from_secs(3)).unwrap();
        let result = finished.recv_timeout(Duration::from_secs(3));
        release.send(()).unwrap();
        result.unwrap();
        let first_change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(first_change.event, Some(first.clone()));
        reading.recv_timeout(Duration::from_secs(3)).unwrap();
        release.send(()).unwrap();
        let second_change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(second_change.event, Some(second));
        assert_eq!(second_change.replaces, vec![first.id()]);
        producer.join().unwrap();
    }

    #[tokio::test]
    async fn blocked_output_does_not_block_producers_or_synchronous_queries() {
        let (output, changes) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let events = FavaEvents::new(Arc::new(EventStore::new(
            SqliteStoreBackend::open(":memory:").unwrap(),
        )));
        events.on_change(Arc::new(move |change| {
            output.send(change).unwrap();
            gate.lock().unwrap().recv().unwrap();
        }));
        let author = TestAccount::new("author");
        let first = record(&author, 1, vec![]).await;
        let second = record(&author, 2, vec![]).await;
        events.accept(first.clone());
        assert_eq!(
            changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
            Some(first.clone())
        );
        let (returned, finished) = mpsc::channel();
        let producer = std::thread::spawn({
            let events = events.clone();
            let second = second.clone();
            move || {
                events.accept(second);
                returned
                    .send(events.query(&[FilterSnapshot::new()], None).unwrap())
                    .unwrap();
            }
        });
        let result = finished.recv_timeout(Duration::from_secs(3));
        release.send(()).unwrap();
        assert_eq!(result.unwrap(), vec![first]);
        assert_eq!(
            changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
            Some(second)
        );
        release.send(()).unwrap();
        producer.join().unwrap();
        drop(events);
        assert!(matches!(
            changes.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[tokio::test]
    async fn due_expiry_runs_before_next_queued_arrival_and_disconnect_drains_input() {
        let cache = Arc::new(EventStore::new(
            SqliteStoreBackend::open(":memory:").unwrap(),
        ));
        let (output, changes) = mpsc::channel();
        let (input, receiver) = mpsc::channel();
        let first = record(&TestAccount::new("first"), 1, vec![]).await;
        // The store applies the change; this test asserts the emitted changes only.
        let second = record(&TestAccount::new("second"), 2, vec![]).await;
        input
            .send(Input::Record(first.clone(), VerifyTrust::Untrusted, None))
            .unwrap();
        input
            .send(Input::Expirations(vec![(
                first.id(),
                Timestamp::from_secs(0),
            )]))
            .unwrap();
        input
            .send(Input::Record(second.clone(), VerifyTrust::Untrusted, None))
            .unwrap();
        drop(input);
        let callback: EventChangeCallback = Arc::new(move |change| output.send(change).unwrap());
        Worker {
            cache,
            output: Arc::new(OnceLock::from(callback)),
            interner: Arc::default(),
            deadlines: BTreeMap::new(),
            displaced: HashMap::new(),
        }
        .run(receiver);
        assert_eq!(changes.recv().unwrap().event, Some(first.clone()));
        let expiry = changes.recv().unwrap();
        assert!(expiry.event.is_none());
        assert_eq!(expiry.deletes, vec![first.id()]);
        assert_eq!(changes.recv().unwrap().event, Some(second.clone()));
        assert!(changes.recv().is_err());
    }

    #[tokio::test]
    async fn a_stale_arrival_after_a_cold_cache_winner_is_superseded() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let old = record(&author, 1, vec![]).await;
        let new = record(&author, 2, vec![]).await;
        backend.write(&[change_of(&new)]).unwrap();
        let (events, changes) = owner(backend);
        events.accept(old.clone());
        let late = changes.recv().unwrap();
        assert_eq!(late.event, Some(old.clone()));
        assert!(late.superseded);
        assert!(late.replaces.is_empty());
        assert!(
            events
                .query(&[FilterSnapshot::new().id(old.id())], None)
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn same_id_arrivals_contribute_signature_and_relay() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let signed = record(&TestAccount::new("author"), 1, vec![]).await;
        let mut event = (*signed.event).clone();
        event.sig = None;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        };
        events.accept_local(unsigned.clone());
        changes.recv().unwrap();
        let shown = EventWithRelays {
            event: Arc::clone(&signed.event),
            relays: [relay.clone()].into(),
        };
        events.accept(shown.clone());
        assert_eq!(changes.recv().unwrap().event, Some(shown.clone()));
        // A repeat of the unsigned local copy is delivered as the live signed one.
        events.accept_local(unsigned.clone());
        assert_eq!(
            changes.recv().unwrap().event,
            Some(wrap((*signed.event).clone()))
        );
        events.accept_local(unsigned.clone());
        assert_eq!(
            changes.recv().unwrap().event,
            Some(wrap((*signed.event).clone()))
        );
        assert_eq!(
            events.query(&[FilterSnapshot::new()], None).unwrap(),
            vec![shown]
        );
    }

    fn shown_by(record: &EventWithRelays, url: &str) -> EventWithRelays {
        EventWithRelays {
            event: Arc::clone(&record.event),
            relays: [RelayUrl::parse(url).unwrap()].into(),
        }
    }

    #[tokio::test]
    async fn unseen_valid_relay_event_is_accepted() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let shown = shown_by(
            &record(&TestAccount::new("author"), 1, vec![]).await,
            "wss://a.example",
        );
        events.accept(shown.clone());
        assert_eq!(changes.recv().unwrap().event, Some(shown));
    }

    #[tokio::test]
    async fn relay_event_with_invalid_signature_is_rejected() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let good = record(&TestAccount::new("author"), 1, vec![]).await;
        let mut forged = (*good.event).clone();
        forged.sig = Some(fava_primitives::Signature::from_byte_array([7; 64]));
        events.accept(EventWithRelays {
            event: Arc::new(forged),
            relays: [RelayUrl::parse("wss://a.example").unwrap()].into(),
        });
        // Accepted after the forged one, so its arrival proves the forged one was dropped.
        let later = shown_by(
            &record(&TestAccount::new("author"), 2, vec![]).await,
            "wss://a.example",
        );
        events.accept(later.clone());
        assert_eq!(changes.recv().unwrap().event, Some(later));
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().id(good.id())], None)
                .unwrap(),
            vec![]
        );
    }

    #[tokio::test]
    async fn held_event_from_second_relay_with_equal_signature_adds_the_relay() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let good = record(&TestAccount::new("author"), 1, vec![]).await;
        events.accept(shown_by(&good, "wss://a.example"));
        changes.recv().unwrap();
        // The second relay's body differs but carries the held signature; the held copy is used.
        let mut copy = (*good.event).clone();
        copy.content = "other".into();
        events.accept(EventWithRelays {
            event: Arc::new(copy),
            relays: [RelayUrl::parse("wss://b.example").unwrap()].into(),
        });
        let accepted = changes.recv().unwrap().event.unwrap();
        assert!(Arc::ptr_eq(&accepted.event, &good.event));
        assert!(
            accepted
                .relays
                .contains(&RelayUrl::parse("wss://b.example").unwrap())
        );
    }

    #[tokio::test]
    async fn held_event_from_second_relay_with_a_different_signature_is_skipped() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let good = record(&TestAccount::new("author"), 1, vec![]).await;
        events.accept(shown_by(&good, "wss://a.example"));
        changes.recv().unwrap();
        let mut copy = (*good.event).clone();
        copy.sig = Some(fava_primitives::Signature::from_byte_array([7; 64]));
        events.accept(EventWithRelays {
            event: Arc::new(copy),
            relays: [RelayUrl::parse("wss://b.example").unwrap()].into(),
        });
        // Accepted after the mismatching copy, so its arrival shows that copy changed nothing.
        let later = shown_by(
            &record(&TestAccount::new("other"), 2, vec![]).await,
            "wss://a.example",
        );
        events.accept(later.clone());
        assert_eq!(changes.recv().unwrap().event, Some(later));
        let held = events
            .query(&[FilterSnapshot::new().id(good.id())], None)
            .unwrap();
        assert_eq!(held.len(), 1);
        assert!(
            !held[0]
                .relays
                .contains(&RelayUrl::parse("wss://b.example").unwrap())
        );
    }

    #[tokio::test]
    async fn forged_body_under_a_cached_id_does_not_delete_the_victims_event() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let victim = TestAccount::new("victim");
        let note = |content: &'static str| {
            built(
                &victim,
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content(content),
            )
        };
        let target = wrap(note("target").await);
        let other = wrap(note("other").await);
        events.accept(target.clone());
        events.accept(other.clone());
        changes.recv().unwrap();
        changes.recv().unwrap();
        // Nothing holds the cached copies in memory.
        let (target_id, other_id) = (target.id(), other.id());
        drop((target, other));
        let mut forged = deletion_at(&victim, 3, vec![Tag::event(target_id)]).await;
        forged.id = other_id;
        events.accept(EventWithRelays {
            event: Arc::new(forged),
            relays: [RelayUrl::parse("wss://a.example").unwrap()].into(),
        });
        // Accepted after the forged one, so its arrival shows the forged one was handled.
        let later = shown_by(&record(&victim, 4, vec![]).await, "wss://a.example");
        events.accept(later);
        while let Ok(change) = changes.recv_timeout(Duration::from_secs(1)) {
            assert!(change.deletes.is_empty());
        }
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().id(target_id)], None)
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn expiry_announces_removal_without_later_input() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let record = record(
            &TestAccount::new("author"),
            1,
            vec![Tag::expiration(Timestamp::now())],
        )
        .await;
        events.accept(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record.clone()));
        let expired = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(expired.deletes, vec![record.id()]);
        assert!(
            events
                .query(&[FilterSnapshot::new().id(record.id())], None)
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn producer_input_retains_processing_after_the_handle_is_dropped() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let input = events.event_callback();
        let processing = Arc::downgrade(&events.inner);
        drop(events);
        let record = record(&TestAccount::new("author"), 1, vec![]).await;
        input(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record));
        assert!(processing.upgrade().is_some());
        drop(input);
        assert!(processing.upgrade().is_none());
    }

    #[tokio::test]
    async fn ordinary_coordinate_deletion_removes_an_event_without_a_d_tag() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let target = record(&author, 1, vec![]).await;
        events.accept(target.clone());
        changes.recv().unwrap();
        let coordinate = target.event.coordinate().unwrap();
        let deletion = deletion_at(&author, 2, vec![Tag::coordinate(&coordinate, None)]).await;
        events.accept(wrap(deletion));
        assert_eq!(changes.recv().unwrap().deletes, vec![target.id()]);
    }

    #[tokio::test]
    async fn ephemeral_event_is_reported_like_any_other() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let ephemeral = built(
            &TestAccount::new("author"),
            EventBuilder::new().kind(20001).set_content("ephemeral"),
        )
        .await;
        let record = wrap(ephemeral);
        events.accept(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record));
    }

    #[tokio::test]
    async fn queried_record_keeps_its_expiry_deadline_after_backend_eviction() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let old = record(
            &author,
            1,
            vec![Tag::expiration(Timestamp::from_secs(
                Timestamp::now().as_secs() + 1,
            ))],
        )
        .await;
        backend.write(&[change_of(&old)]).unwrap();
        let (events, changes) = owner(backend.clone());
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().id(old.id())], None)
                .unwrap(),
            vec![old.clone()]
        );
        events.accept(record(&author, 2, vec![]).await);
        assert!(changes.recv().unwrap().replaces.contains(&old.id()));
        backend
            .write(&[EventChange {
                deletes: vec![old.id()],
                ..Default::default()
            }])
            .unwrap();
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(old.id())])
                .unwrap()
                .is_empty()
        );
        assert!(
            changes
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .deletes
                .contains(&old.id())
        );
    }

    #[tokio::test]
    async fn ordinary_arrivals_only_check_the_exact_marker_and_submit_the_contribution() {
        struct NoHistory;
        impl EventCache for NoHistory {
            fn query(
                &self,
                _: &[FilterSnapshot],
                _: Option<&BTreeSet<RelayUrl>>,
            ) -> Result<Vec<EventWithRelays>, CacheError> {
                panic!("ordinary input read events");
            }
            fn latest(&self, _: &Coordinate) -> Result<CoordinateState, CacheError> {
                panic!("ordinary input read coordinate history");
            }
            fn is_deleted(&self, _: &EventId, _: &PublicKey) -> Result<bool, CacheError> {
                Ok(false)
            }
            fn count(&self) -> Result<u64, CacheError> {
                panic!("ordinary input counted events");
            }
            fn set_intended_relays(&self, _: EventId, _: BTreeSet<RelayUrl>) {
                panic!("ordinary input changed publication intentions");
            }
            fn intended_relays(&self, _: &EventId) -> BTreeSet<RelayUrl> {
                BTreeSet::new()
            }
            fn write(&self, changes: &[EventChange]) {
                let [change] = changes else {
                    panic!("ordinary input writes one change");
                };
                assert!(change.event.is_some());
                assert!(!change.superseded);
                assert!(change.replaces.is_empty());
                assert!(change.deletes.is_empty());
                assert!(change.mark_deleted.is_empty());
            }
            fn stop(&self, _: &Event, _: &[DeletionTarget]) {
                panic!("ordinary input stopped an event");
            }
            fn flush(&self) {}
        }
        let (output, changes) = mpsc::channel();
        let events = FavaEvents::new(Arc::new(NoHistory));
        events.on_change(Arc::new(move |change| output.send(change).unwrap()));
        let event = built(
            &TestAccount::new("author"),
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("ordinary"),
        )
        .await;
        let record = wrap(event);
        for _ in 0..100 {
            events.accept_local(record.clone());
        }
        for _ in 0..100 {
            assert_eq!(
                changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
                Some(record.clone())
            );
        }
    }

    #[tokio::test]
    async fn deletion_before_targets_is_author_qualified_and_coordinate_cutoff_spares_newer() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let alice_event = record(&alice, 1, vec![]).await;
        let bob_event = record(&bob, 1, vec![]).await;
        let coordinate = alice_event.event.coordinate().unwrap();
        let bob_coordinate = bob_event.event.coordinate().unwrap();
        let deletion = deletion_at(
            &alice,
            2,
            vec![
                Tag::event(alice_event.id()),
                Tag::event(bob_event.id()),
                Tag::coordinate(&coordinate, None),
                Tag::coordinate(&bob_coordinate, None),
            ],
        )
        .await;
        events.accept(wrap(deletion.clone()));
        // Nothing is cached yet, so the deletion resolves to no IDs.
        let effect = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(effect.event.unwrap().event.id, deletion.id);
        assert!(effect.deletes.is_empty());
        assert_eq!(
            effect.mark_deleted.into_iter().collect::<BTreeSet<_>>(),
            BTreeSet::from([
                DeletionTarget::Id {
                    id: alice_event.id(),
                    author: alice.public_key(),
                },
                DeletionTarget::Id {
                    id: bob_event.id(),
                    author: alice.public_key(),
                },
                DeletionTarget::Coordinate {
                    coordinate,
                    before: Timestamp::from_secs(2),
                },
            ])
        );
        // Alice's event is already deleted: nothing is emitted for it, so the next change is Bob's.
        assert!(handled(&events, alice_event).is_none());
        let at_cutoff = record(&alice, 2, vec![]).await;
        assert!(handled(&events, at_cutoff).is_none());
        events.accept(bob_event.clone());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(bob_event.clone()));
        assert!(change.deletes.is_empty());
        let newer = record(&alice, 3, vec![]).await;
        events.accept(newer.clone());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(newer.clone()));
        assert!(change.deletes.is_empty());
    }

    #[tokio::test]
    async fn deletion_after_arrivals_deletes_only_the_authors_events() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let alice_event = record(&alice, 1, vec![]).await;
        let bob_event = record(&bob, 1, vec![]).await;
        events.accept(alice_event.clone());
        events.accept(bob_event.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let deletion = deletion_at(
            &alice,
            2,
            vec![Tag::event(alice_event.id()), Tag::event(bob_event.id())],
        )
        .await;
        events.accept(wrap(deletion));
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.deletes, vec![alice_event.id()]);
    }

    #[tokio::test]
    async fn coordinate_deletion_resolves_to_the_current_version_only() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let v1 = record(&author, 1, vec![]).await;
        let v2 = record(&author, 3, vec![]).await;
        events.accept(v1.clone());
        events.accept(v2.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let deletion = async |at| -> EventWithRelays {
            wrap(
                deletion_at(
                    &author,
                    at,
                    vec![Tag::coordinate(&v1.event.coordinate().unwrap(), None)],
                )
                .await,
            )
        };
        // Older than the current version: no ID is deleted.
        events.accept(deletion(2).await);
        assert!(
            changes
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .deletes
                .is_empty()
        );
        events.accept(deletion(4).await);
        assert_eq!(
            changes
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .deletes,
            vec![v2.id()]
        );
    }

    #[tokio::test]
    async fn expired_arrival_is_dropped_like_a_deleted_one() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let old = record(&author, 1, vec![]).await;
        events.accept(old.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let expired = record(&author, 2, vec![Tag::expiration(Timestamp::from_secs(1))]).await;
        events.accept(expired);
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().kind(KIND_METADATA)], None)
                .unwrap(),
            vec![old]
        );
        let plain = record(
            &TestAccount::new("other"),
            1,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        )
        .await;
        events.accept(plain);
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[tokio::test]
    async fn querying_excluded_expired_event_does_not_reschedule_removal() {
        let expired = record(
            &TestAccount::new("author"),
            1,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        )
        .await;
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        backend.write(&[change_of(&expired)]).unwrap();
        let cache = Arc::new(EventStore::new(backend.clone()));
        let (output, changes) = mpsc::channel();
        let events = FavaEvents::new(cache);
        events.on_change(Arc::new(move |change| output.send(change).unwrap()));
        for _ in 0..10 {
            assert!(
                events
                    .query(&[FilterSnapshot::new()], None)
                    .unwrap()
                    .is_empty()
            );
        }
        // The cache deleted what it dropped, so the event does not linger in storage.
        for _ in 0..100 {
            if backend
                .read(&[FilterSnapshot::new().id(expired.id())])
                .unwrap()
                .is_empty()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(expired.id())])
                .unwrap()
                .is_empty()
        );
        drop(events);
        assert!(matches!(
            changes.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    fn confirmed(record: &EventWithRelays) -> EventWithRelays {
        EventWithRelays {
            event: Arc::clone(&record.event),
            relays: [RelayUrl::parse("wss://relay.example").unwrap()].into(),
        }
    }

    #[tokio::test]
    async fn stopping_an_unconfirmed_event_removes_it_and_a_confirmed_one_stays() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let stop = events.stop_callback();
        let unconfirmed = record(&TestAccount::new("author"), 1, vec![]).await;
        events.accept(unconfirmed.clone());
        changes.recv().unwrap();
        stop(unconfirmed.id());
        let removal = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(removal.event.is_none());
        assert_eq!(removal.deletes, vec![unconfirmed.id()]);
        assert!(
            events
                .query(&[FilterSnapshot::new()], None)
                .unwrap()
                .is_empty()
        );
        let kept = confirmed(&record(&TestAccount::new("other"), 1, vec![]).await);
        events.accept(kept.clone());
        changes.recv().unwrap();
        stop(kept.id());
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
        assert_eq!(
            events.query(&[FilterSnapshot::new()], None).unwrap(),
            vec![kept]
        );
    }

    #[tokio::test]
    async fn stopped_replacement_gives_the_previous_version_back() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let previous = confirmed(&record(&author, 1, vec![]).await);
        let replacement = record(&author, 2, vec![]).await;
        events.accept(previous.clone());
        events.accept_local(replacement.clone());
        changes.recv().unwrap();
        changes.recv().unwrap();
        // Hard-deleted from storage while the replacement is current; stashed in Worker::displaced.
        assert!(
            events
                .query(&[FilterSnapshot::new().id(previous.id())], None)
                .unwrap()
                .is_empty()
        );
        events.stop_callback()(replacement.id());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(previous.clone()));
        assert!(!change.superseded);
        assert_eq!(change.deletes, vec![replacement.id()]);
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().kind(KIND_METADATA)], None)
                .unwrap(),
            vec![previous]
        );
    }

    #[tokio::test]
    async fn stopped_first_version_leaves_no_current_version_behind() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let stopped = record(&author, 2, vec![]).await;
        events.accept_local(stopped.clone());
        changes.recv().unwrap();
        events.stop_callback()(stopped.id());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        // An older version a relay sends afterwards is the current one, not superseded.
        let older = record(&author, 1, vec![]).await;
        events.accept(older.clone());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(older.clone()));
        assert!(!change.superseded);
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().kind(KIND_METADATA)], None)
                .unwrap(),
            vec![older]
        );
    }

    #[tokio::test]
    async fn stopped_deletion_lets_its_targets_back_in() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let target = record(&author, 1, vec![]).await;
        let coordinate = target.event.coordinate().unwrap();
        events.accept(target.clone());
        changes.recv().unwrap();
        let deletion = wrap(
            deletion_at(
                &author,
                3,
                vec![Tag::event(target.id()), Tag::coordinate(&coordinate, None)],
            )
            .await,
        );
        events.accept(deletion.clone());
        assert_eq!(changes.recv().unwrap().deletes, vec![target.id()]);
        // While the deletion stands, the target and a version before its cutoff are rejected.
        let between = record(&author, 2, vec![]).await;
        events.accept(target.clone());
        events.accept(between.clone());
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
        events.stop_callback()(deletion.id());
        let removal = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(removal.deletes, vec![deletion.id()]);
        events.accept(target.clone());
        assert_eq!(changes.recv().unwrap().event, Some(target));
        events.accept(between.clone());
        assert_eq!(changes.recv().unwrap().event, Some(between));
    }

    #[tokio::test]
    async fn stopping_a_deletion_after_relay_confirmation_keeps_its_markers() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let target = record(&author, 1, vec![]).await;
        let coordinate = target.event.coordinate().unwrap();
        let deletion = wrap(
            deletion_at(
                &author,
                3,
                vec![Tag::event(target.id()), Tag::coordinate(&coordinate, None)],
            )
            .await,
        );
        assert!(handled(&events, deletion.clone()).is_some());
        let confirmed = confirmed(&deletion);
        assert!(handled(&events, confirmed.clone()).is_some());
        assert_eq!(changes.try_iter().count(), 2);

        events.stop_callback()(deletion.id());
        assert!(handled(&events, target).is_none());
        assert!(handled(&events, record(&author, 2, vec![]).await).is_none());
        assert!(changes.try_recv().is_err());
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().id(deletion.id())], None)
                .unwrap(),
            vec![confirmed]
        );
    }

    #[tokio::test]
    async fn a_settled_task_runs_after_every_earlier_arrival_is_delivered_or_rejected() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let first = record(&author, 1, vec![]).await;
        let second = record(&author, 2, vec![]).await;
        let mut forged = record(&author, 3, vec![]).await;
        let mut event = (*forged.event).clone();
        event.content = "tampered".into();
        forged.event = Arc::new(event);
        forged.relays = [RelayUrl::parse("wss://r.example").unwrap()].into();
        for arrival in [first.clone(), forged, second.clone()] {
            events.accept(arrival);
        }
        let (done, settled) = mpsc::channel();
        (events.input().settled)(Box::new(move || done.send(()).unwrap()));
        settled.recv().unwrap();
        let delivered: Vec<_> = changes
            .try_iter()
            .map(|c| c.event.unwrap().event.id)
            .collect();
        assert_eq!(delivered, vec![first.id(), second.id()]);
    }

    fn handled(events: &FavaEvents, arrival: EventWithRelays) -> Option<Arc<Event>> {
        let (done, outcome) = mpsc::channel();
        (events.input().record)(
            arrival,
            Some(Box::new(move |event| done.send(event).unwrap())),
        );
        outcome.recv().unwrap()
    }

    #[tokio::test]
    async fn a_continuation_gets_the_verified_event_or_none() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let first = record(&author, 1, vec![]).await;
        let mut forged = record(&author, 2, vec![]).await;
        let mut tampered = (*forged.event).clone();
        tampered.content = "tampered".into();
        forged.event = Arc::new(tampered);
        forged.relays = [RelayUrl::parse("wss://r.example").unwrap()].into();

        // An invalid arrival is rejected: the continuation hears None and on_change hears nothing.
        assert!(handled(&events, forged).is_none());
        assert!(changes.try_recv().is_err());

        // A valid arrival is handled after on_change ran.
        let kept = handled(&events, first.clone()).unwrap();
        assert_eq!(kept.id, first.id());
        assert_eq!(changes.try_recv().unwrap().event.unwrap().event.id, kept.id);

        // A repeat delivers the copy already held.
        let repeat = EventWithRelays {
            event: Arc::new((*first.event).clone()),
            relays: [RelayUrl::parse("wss://r.example").unwrap()].into(),
        };
        let again = handled(&events, repeat).unwrap();
        assert!(Arc::ptr_eq(&kept, &again));

        // An arrival that a deletion already covers is dropped.
        let deletion = deletion_at(&author, 5, vec![Tag::event(first.id())]).await;
        assert!(handled(&events, wrap(deletion)).is_some());
        assert!(handled(&events, first).is_none());
    }

    #[tokio::test]
    async fn delivery_and_query_share_one_copy_of_a_live_event() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let record = record(&TestAccount::new("author"), 1, vec![]).await;
        events.accept(record.clone());
        let delivered = changes.recv().unwrap().event.unwrap().event;
        let queried = events
            .query(&[FilterSnapshot::new().id(record.id())], None)
            .unwrap();
        assert!(Arc::ptr_eq(&delivered, &queried[0].event));
        // A repeat from another relay carries a different copy; the live one is delivered.
        let repeat = EventWithRelays {
            event: Arc::new((*record.event).clone()),
            relays: [RelayUrl::parse("wss://r.example").unwrap()].into(),
        };
        events.accept(repeat);
        let again = changes.recv().unwrap().event.unwrap().event;
        assert!(Arc::ptr_eq(&delivered, &again));
        assert!(Arc::ptr_eq(
            &delivered,
            &events.event(&record.id()).unwrap()
        ));
    }

    #[tokio::test]
    async fn an_event_nobody_holds_is_not_kept_alive_by_the_map() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let ephemeral = built(
            &TestAccount::new("author"),
            EventBuilder::new().kind(20_000),
        )
        .await;
        let id = ephemeral.id;
        events.accept(wrap(ephemeral));
        let delivered = changes.recv().unwrap().event.unwrap().event;
        assert!(events.event(&id).is_some());
        drop(delivered);
        assert!(events.event(&id).is_none());
    }

    #[tokio::test]
    async fn a_signed_arrival_replaces_a_live_unsigned_copy() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let signed = record(&TestAccount::new("author"), 1, vec![]).await;
        let mut unsigned = (*signed.event).clone();
        unsigned.sig = None;
        events.accept_local(wrap(unsigned));
        let first = changes.recv().unwrap().event.unwrap().event;
        assert!(first.sig.is_none());
        events.accept(signed.clone());
        let second = changes.recv().unwrap().event.unwrap().event;
        assert!(second.sig.is_some());
        assert!(Arc::ptr_eq(&second, &events.event(&signed.id()).unwrap()));
        // An unsigned local repeat afterwards gets the signed copy.
        let mut unsigned = (*signed.event).clone();
        unsigned.sig = None;
        events.accept_local(wrap(unsigned));
        let third = changes.recv().unwrap().event.unwrap().event;
        assert!(Arc::ptr_eq(&second, &third));
    }

    #[tokio::test]
    async fn a_deletion_reaches_a_live_event_the_cache_does_not_hold() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let ephemeral = built(&author, EventBuilder::new().kind(20_000)).await;
        let id = ephemeral.id;
        events.accept(wrap(ephemeral));
        let _held = changes.recv().unwrap().event.unwrap().event;
        let deletion = built(
            &author,
            EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .add_tags([Tag::event(id)]),
        )
        .await;
        events.accept(wrap(deletion));
        assert_eq!(changes.recv().unwrap().deletes, vec![id]);
    }

    #[tokio::test]
    async fn untrusted_accept_and_event_callback_reject_unsigned_and_forged_even_without_relays() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let signed = record(&author, 1, vec![]).await;

        let mut unsigned = (*signed.event).clone();
        unsigned.sig = None;
        let unsigned_id = unsigned.id;
        events.accept(wrap(unsigned.clone()));
        events.event_callback()(wrap(unsigned));

        let mut forged = (*signed.event).clone();
        forged.sig = Some(fava_primitives::Signature::from_byte_array([7; 64]));
        events.accept(wrap(forged));

        // Follow with a valid signed event without relays to flush the worker queue.
        let valid = record(&author, 2, vec![]).await;
        events.accept(valid.clone());
        let delivered = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(delivered.event, Some(valid));
        assert!(changes.try_recv().is_err());
        assert!(
            events
                .query(&[FilterSnapshot::new().id(unsigned_id)], None)
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn accept_local_and_local_event_callback_accept_unsigned_drafts() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let draft1 = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("draft1")
            .created_at(Timestamp::from_secs(1))
            .finalize(author.public_key())
            .unwrap();
        let draft2 = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("draft2")
            .created_at(Timestamp::from_secs(2))
            .finalize(author.public_key())
            .unwrap();
        assert!(draft1.sig.is_none() && draft2.sig.is_none());

        events.accept_local(wrap(draft1.clone()));
        events.local_event_callback()(wrap(draft2.clone()));

        assert_eq!(
            changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
            Some(wrap(draft1.clone()))
        );
        assert_eq!(
            changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
            Some(wrap(draft2.clone()))
        );
    }

    #[tokio::test]
    async fn displaced_v1_survives_chained_unconfirmed_drafts_and_is_dropped_on_confirmation() {
        // Case 1: confirmed V1 -> unconfirmed V2 -> unconfirmed V3 -> stop(V3) restores V1.
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let author = TestAccount::new("author");
        let v1 = confirmed(&record(&author, 1, vec![]).await);
        let v2 = record(&author, 2, vec![]).await;
        let v3 = record(&author, 3, vec![]).await;
        events.accept(v1.clone());
        events.accept_local(v2.clone());
        events.accept_local(v3.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        changes.recv_timeout(Duration::from_secs(3)).unwrap();

        // Stopping already-replaced V2 is a no-op and must not clear stashed V1.
        events.stop_callback()(v2.id());
        // Stopping current unconfirmed V3 restores confirmed V1.
        events.stop_callback()(v3.id());
        let restored = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(restored.event, Some(v1.clone()));
        assert_eq!(restored.deletes, vec![v3.id()]);
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().kind(KIND_METADATA)], None)
                .unwrap(),
            vec![v1.clone()]
        );

        // Case 2: confirmed V1 -> unconfirmed V2 -> relay confirms V2 -> V1 is dropped.
        let v4 = record(&author, 4, vec![]).await;
        events.accept_local(v4.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let v4_confirmed = confirmed(&v4);
        events.accept(v4_confirmed.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();

        // Stop on confirmed V4 does nothing; V4 stays current.
        events.stop_callback()(v4.id());
        let (done, settled) = mpsc::channel();
        (events.input().settled)(Box::new(move || done.send(()).unwrap()));
        settled.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(changes.try_recv().is_err());
        assert_eq!(
            events
                .query(&[FilterSnapshot::new().kind(KIND_METADATA)], None)
                .unwrap(),
            vec![v4_confirmed]
        );
    }

    #[tokio::test]
    async fn cache_errors_drop_arrivals_abort_stops_and_skip_intended_emissions() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        struct FailingCache {
            inner: EventStore<SqliteStoreBackend>,
            fail_reads: AtomicBool,
            writes: AtomicUsize,
            stops: AtomicUsize,
        }
        impl EventCache for FailingCache {
            fn query(
                &self,
                filters: &[FilterSnapshot],
                admitted: Option<&BTreeSet<RelayUrl>>,
            ) -> Result<Vec<EventWithRelays>, CacheError> {
                if self.fail_reads.load(Ordering::Acquire) {
                    return Err(CacheError("disk error".into()));
                }
                self.inner.query(filters, admitted)
            }
            fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
                if self.fail_reads.load(Ordering::Acquire) {
                    return Err(CacheError("disk error".into()));
                }
                self.inner.latest(coordinate)
            }
            fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
                if self.fail_reads.load(Ordering::Acquire) {
                    return Err(CacheError("disk error".into()));
                }
                self.inner.is_deleted(id, author)
            }
            fn count(&self) -> Result<u64, CacheError> {
                if self.fail_reads.load(Ordering::Acquire) {
                    return Err(CacheError("disk error".into()));
                }
                self.inner.count()
            }
            fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
                self.inner.set_intended_relays(id, relays);
            }
            fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
                self.inner.intended_relays(id)
            }
            fn write(&self, change: &[EventChange]) {
                self.writes.fetch_add(1, Ordering::Relaxed);
                self.inner.write(change);
            }
            fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
                self.stops.fetch_add(1, Ordering::Relaxed);
                self.inner.stop(stopped, unmark);
            }
            fn flush(&self) {
                self.inner.flush();
            }
        }

        let cache = Arc::new(FailingCache {
            inner: EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()),
            fail_reads: AtomicBool::new(false),
            writes: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
        });
        let (tx, changes) = mpsc::channel();
        let events = FavaEvents::new(Arc::clone(&cache) as Arc<dyn EventCache>);
        events.on_change(Arc::new(move |change| tx.send(change).unwrap()));

        let author = TestAccount::new("author");
        let existing = record(&author, 1, vec![]).await;
        events.accept_local(existing.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let writes_before = cache.writes.load(Ordering::Relaxed);

        // Start failing all cache reads.
        cache.fail_reads.store(true, Ordering::Release);

        // query propagates CacheError.
        assert_eq!(
            events.query(&[FilterSnapshot::new()], None),
            Err(CacheError("disk error".into()))
        );

        // accept returns None to continuation without writing or emitting.
        let arriving = record(&author, 2, vec![]).await;
        assert!(handled(&events, arriving).is_none());

        // stop aborts without calling cache.stop or emitting.
        events.stop_callback()(existing.id());

        // intended skips emitting.
        events.intention_callback()(
            existing.id(),
            [RelayUrl::parse("wss://r.example").unwrap()].into(),
        );

        // Drain worker queue.
        let (done, settled) = mpsc::channel();
        (events.input().settled)(Box::new(move || done.send(()).unwrap()));
        settled.recv_timeout(Duration::from_secs(3)).unwrap();

        assert_eq!(cache.writes.load(Ordering::Relaxed), writes_before);
        assert_eq!(cache.stops.load(Ordering::Relaxed), 0);
        assert!(changes.try_recv().is_err());
    }
}
