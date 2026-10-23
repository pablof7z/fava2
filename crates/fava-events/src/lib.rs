//! Shared event interpretation with background input processing.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    DeletionTarget, Event, EventChange, EventChangeCallback, EventRank, EventRecord,
    EventRecordCallback, EventStopCallback, EventWithRelays, deletion_targets, expired,
};
use fava_event_store::{CacheWrite, EventCache};
use nostr::prelude::{EventId, Filter, Timestamp};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::time::Duration;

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
    fn record(&self, record: EventRecord) -> EventRecord {
        let event = self.intern(record.event());
        if Arc::ptr_eq(&event, record.event()) {
            record
        } else {
            EventRecord::new(event, record.relays().clone())
        }
    }
}

enum Input {
    Record(EventRecord),
    Stopped(EventId),
    Expirations(Vec<(EventId, Timestamp)>),
}
struct Worker {
    cache: Arc<dyn EventCache>,
    output: Arc<OnceLock<EventChangeCallback>>,
    interner: Arc<Interner>,
    deadlines: BTreeMap<Timestamp, BTreeSet<EventId>>,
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

    /// Queues an arrival without waiting for cache work or the output callback.
    pub fn accept(&self, record: EventRecord) {
        self.inner.send(Input::Record(record));
    }

    /// Supplies the same record input to every producer. The callback retains processing
    /// state independently of this handle.
    pub fn event_callback(&self) -> EventRecordCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |record| inner.send(Input::Record(record)))
    }

    /// Supplies the same stop input to every producer: the app stopped publishing this event.
    /// Applied in order with the records. An event that no relay has confirmed is removed.
    pub fn stop_callback(&self) -> EventStopCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |id| inner.send(Input::Stopped(id)))
    }

    /// The cache's query: matching current events, newest first. The cache owns version
    /// selection and never returns a deleted event. Expired events are left out, and the
    /// returned events' expiry deadlines are scheduled.
    pub fn query(&self, filters: &[Filter]) -> Vec<EventWithRelays> {
        let now = Timestamp::now();
        let records: Vec<_> = self
            .inner
            .cache
            .query(filters)
            .into_iter()
            .filter(|record| !expired(record.event(), now))
            .collect();
        let expirations = expirations(&records);
        if !expirations.is_empty() {
            self.inner.send(Input::Expirations(expirations));
        }
        records
            .into_iter()
            .map(|record| EventWithRelays::from(self.inner.interner.record(record)))
            .collect()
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
                Ok(Input::Record(record)) => self.accept(record),
                Ok(Input::Stopped(id)) => self.stop(id),
                Ok(Input::Expirations(expirations)) => self.schedule(expirations),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn accept(&mut self, record: EventRecord) {
        let record = self.interner.record(record);
        let change = {
            let event = record.event();
            let state = event
                .coordinate()
                .and_then(|coordinate| self.cache.latest(&coordinate))
                .unwrap_or_default();
            // An arrival that is already deleted has no effect on anything: nothing is
            // written and nothing is emitted.
            if self
                .cache
                .is_deleted(&event.id, &event.pubkey)
                .unwrap_or(false)
                || state
                    .deleted_before
                    .is_some_and(|cutoff| event.created_at <= cutoff)
            {
                return;
            }
            let mut latest = BTreeMap::new();
            let mut superseded = false;
            let mut replaces = Vec::new();
            if let Some(coordinate) = event.coordinate() {
                let incoming = EventRank::of(event);
                let winner = match state.latest {
                    Some(known) if known.newer_than(incoming) => {
                        superseded = true;
                        known
                    }
                    Some(known) if incoming.newer_than(known) => {
                        replaces.push(known.id);
                        incoming
                    }
                    _ => incoming,
                };
                latest.insert(coordinate, Some(winner));
            }
            let deletions = deletion_targets(event);
            let mut deletes = BTreeSet::new();
            for target in &deletions {
                match target {
                    DeletionTarget::Id { id, author } => {
                        // The target is looked up in memory, then in the cache; one found in
                        // neither is recorded as a marker only.
                        let target = self.interner.get(id).or_else(|| {
                            let found = self.cache.query(&[Filter::new().id(*id)]);
                            found.into_iter().next().map(|r| Arc::clone(r.event()))
                        });
                        if target.is_some_and(|target| target.pubkey == *author) {
                            deletes.insert(*id);
                        }
                    }
                    DeletionTarget::Coordinate { coordinate, before } => {
                        // Only the current version is deleted; older versions are not looked up.
                        if let Some(current) = self
                            .cache
                            .latest(coordinate)
                            .and_then(|state| state.latest)
                            .filter(|current| current.created_at <= *before)
                        {
                            deletes.insert(current.id);
                        }
                    }
                }
            }
            let mut removed = deletes.clone();
            let expired = expired(event, Timestamp::now());
            if expired {
                removed.insert(record.id());
            } else {
                self.schedule(expirations(std::slice::from_ref(&record)));
            }
            self.cache.write(CacheWrite {
                records: vec![record.clone()],
                latest,
                deletions,
                removed,
                ..Default::default()
            });
            // An expired deletion or newer version keeps its effects but is not itself shown.
            let event = (!expired).then(|| EventWithRelays::from(record));
            EventChange {
                superseded: superseded && event.is_some(),
                event,
                replaces,
                deletes: deletes.into_iter().collect(),
            }
        };
        if change.event.is_some() || !change.replaces.is_empty() || !change.deletes.is_empty() {
            self.emit(change);
        }
    }

    /// Undoes an unconfirmed publication. An event any relay has confirmed stays: it is a real
    /// event now. Otherwise its row leaves the cache, a deletion's markers go with it, and a
    /// current version gives its coordinate back to the previous one.
    fn stop(&mut self, id: EventId) {
        let Some(record) = self.cache.query(&[Filter::new().id(id)]).into_iter().next() else {
            return;
        };
        if record.relays().values().any(Option::is_some) {
            return;
        }
        let event = record.event();
        let mut write = CacheWrite {
            removed: BTreeSet::from([id]),
            unmarks: deletion_targets(event),
            ..Default::default()
        };
        let mut restored = None;
        if let Some(coordinate) = event.coordinate() {
            let state = self.cache.latest(&coordinate).unwrap_or_default();
            if state.latest.is_some_and(|rank| rank.id == id) {
                // Versions come newest first. One at or before a coordinate cutoff is deleted.
                restored = self
                    .cache
                    .versions(&coordinate)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|version| {
                        version.id() != id
                            && state
                                .deleted_before
                                .is_none_or(|cutoff| version.event().created_at > cutoff)
                    });
                write.latest.insert(
                    coordinate,
                    restored
                        .as_ref()
                        .map(|version| EventRank::of(version.event())),
                );
            }
        }
        self.cache.write(write);
        let restored = restored
            .map(|version| self.interner.record(version))
            .filter(|version| !expired(version.event(), Timestamp::now()));
        if let Some(version) = &restored {
            self.schedule(expirations(std::slice::from_ref(version)));
        }
        self.emit(EventChange {
            event: restored.map(EventWithRelays::from),
            deletes: vec![id],
            ..Default::default()
        });
    }

    fn emit(&self, change: EventChange) {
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
            self.cache.write(CacheWrite {
                removed: deletes.clone(),
                ..Default::default()
            });
            self.emit(EventChange {
                deletes: deletes.into_iter().collect(),
                ..Default::default()
            });
        }
    }
}

fn expirations(records: &[EventRecord]) -> Vec<(EventId, Timestamp)> {
    records
        .iter()
        .filter_map(|record| {
            record.event().tags.expiration().map(|at| {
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
    use fava_event_model::CoordinateState;
    use fava_event_model::Event;
    use fava_event_store::{EventStore, StoreBackend};
    use fava_event_store_sqlite::SqliteStoreBackend;
    use nostr::prelude::{
        Coordinate, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag,
    };
    use std::sync::Mutex;

    fn record(keys: &Keys, at: u64, tags: Vec<Tag>) -> EventRecord {
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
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
        fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
            self.cache.query(filters)
        }

        fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState> {
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            self.cache.latest(coordinate)
        }

        fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventRecord>> {
            self.cache.versions(coordinate)
        }

        fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool> {
            self.cache.is_deleted(id, author)
        }

        fn write(&self, update: CacheWrite) {
            self.cache.write(update);
        }
    }

    #[test]
    fn producers_return_while_cache_work_is_blocked_and_arrivals_stay_ordered() {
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
        let keys = Keys::generate();
        let first = record(&keys, 1, vec![]);
        let second = record(&keys, 2, vec![]);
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
        assert_eq!(first_change.event, Some(first.clone().into()));
        reading.recv_timeout(Duration::from_secs(3)).unwrap();
        release.send(()).unwrap();
        let second_change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(second_change.event, Some(second.into()));
        assert_eq!(second_change.replaces, vec![first.id()]);
        producer.join().unwrap();
    }

    #[test]
    fn blocked_output_does_not_block_producers_or_synchronous_queries() {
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
        let keys = Keys::generate();
        let first = record(&keys, 1, vec![]);
        let second = record(&keys, 2, vec![]);
        events.accept(first.clone());
        assert_eq!(
            changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
            Some(first.clone().into())
        );
        let (returned, finished) = mpsc::channel();
        let producer = std::thread::spawn({
            let events = events.clone();
            let second = second.clone();
            move || {
                events.accept(second);
                returned.send(events.query(&[Filter::new()])).unwrap();
            }
        });
        let result = finished.recv_timeout(Duration::from_secs(3));
        release.send(()).unwrap();
        assert_eq!(result.unwrap(), vec![first.into()]);
        assert_eq!(
            changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
            Some(second.into())
        );
        release.send(()).unwrap();
        producer.join().unwrap();
        drop(events);
        assert!(matches!(
            changes.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn due_expiry_runs_before_next_queued_arrival_and_disconnect_drains_input() {
        let cache = Arc::new(EventStore::new(
            SqliteStoreBackend::open(":memory:").unwrap(),
        ));
        let (output, changes) = mpsc::channel();
        let (input, receiver) = mpsc::channel();
        let first = record(&Keys::generate(), 1, vec![]);
        let second = record(&Keys::generate(), 2, vec![]);
        input.send(Input::Record(first.clone())).unwrap();
        input
            .send(Input::Expirations(vec![(
                first.id(),
                Timestamp::from_secs(0),
            )]))
            .unwrap();
        input.send(Input::Record(second.clone())).unwrap();
        drop(input);
        let callback: EventChangeCallback = Arc::new(move |change| output.send(change).unwrap());
        Worker {
            cache: cache.clone(),
            output: Arc::new(OnceLock::from(callback)),
            interner: Arc::default(),
            deadlines: BTreeMap::new(),
        }
        .run(receiver);
        assert_eq!(changes.recv().unwrap().event, Some(first.clone().into()));
        let expiry = changes.recv().unwrap();
        assert!(expiry.event.is_none());
        assert_eq!(expiry.deletes, vec![first.id()]);
        assert_eq!(changes.recv().unwrap().event, Some(second.clone().into()));
        assert!(changes.recv().is_err());
        assert!(cache.query(&[Filter::new().id(first.id())]).is_empty());
        assert_eq!(cache.query(&[Filter::new().id(second.id())]), vec![second]);
    }

    #[test]
    fn query_combines_matching_records_and_applies_replacement_and_limits() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![Tag::hashtag("rust")]);
        let new = record(&keys, 2, vec![Tag::hashtag("other")]);
        let newest = record(&Keys::generate(), 3, vec![]);
        events.accept(old.clone());
        events.accept(new.clone());
        events.accept(newest.clone());
        for _ in 0..3 {
            changes.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        assert!(events.query(&[Filter::new().hashtag("rust")]).is_empty());
        assert_eq!(
            events.query(&[
                Filter::new().kind(Kind::Metadata).limit(1),
                Filter::new().id(old.id()),
            ]),
            vec![newest.into(), old.clone().into()]
        );
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::event(old.id())])
            .custom_created_at(Timestamp::from_secs(4))
            .finalize(&keys)
            .unwrap()
            .into();
        events.accept(EventRecord::new(Arc::new(deletion), Default::default()));
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(events.query(&[Filter::new().id(old.id())]).is_empty());
    }

    #[test]
    fn cold_cache_winner_survives_stale_input_and_the_stale_version_is_readable_by_id() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![]);
        let new = record(&keys, 2, vec![]);
        let coordinate = new.event().coordinate().unwrap();
        backend
            .write(&CacheWrite {
                records: vec![new.clone()],
                latest: [(coordinate, Some(EventRank::of(new.event())))].into(),
                ..Default::default()
            })
            .unwrap();
        let (events, changes) = owner(backend);
        events.accept(old.clone());
        let late = changes.recv().unwrap();
        assert_eq!(late.event, Some(old.clone().into()));
        assert!(late.superseded);
        assert!(late.replaces.is_empty());
        assert_eq!(
            events.query(&[Filter::new().id(old.id())]),
            vec![old.into()]
        );
        assert_eq!(
            events.query(&[Filter::new().kind(Kind::Metadata)]),
            vec![new.into()]
        );
    }

    #[test]
    fn same_id_arrivals_contribute_signature_and_observed_relay() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let signed = record(&Keys::generate(), 1, vec![]);
        let mut event = (**signed.event()).clone();
        event.sig = None;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = EventRecord::new(Arc::new(event), BTreeMap::from([(relay.clone(), None)]));
        events.accept(unsigned.clone());
        changes.recv().unwrap();
        let confirmed = EventRecord::new(
            Arc::clone(signed.event()),
            BTreeMap::from([(relay.clone(), Some(Timestamp::from_secs(3)))]),
        );
        events.accept(confirmed.clone());
        assert_eq!(
            changes.recv().unwrap().event,
            Some(confirmed.clone().into())
        );
        // A repeat of the unsigned copy is delivered as the live signed one.
        events.accept(unsigned.clone());
        assert_eq!(
            changes.recv().unwrap().event,
            Some(confirmed.clone().into())
        );
        events.accept(unsigned.clone());
        assert_eq!(
            changes.recv().unwrap().event,
            Some(confirmed.clone().into())
        );
        assert_eq!(events.query(&[Filter::new()]), vec![confirmed.into()]);
    }

    #[test]
    fn expiry_announces_removal_without_later_input() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let record = record(
            &Keys::generate(),
            1,
            vec![Tag::expiration(Timestamp::now())],
        );
        events.accept(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record.clone().into()));
        let expired = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(expired.deletes, vec![record.id()]);
        assert!(events.query(&[Filter::new().id(record.id())]).is_empty());
    }

    #[test]
    fn producer_input_retains_processing_after_the_handle_is_dropped() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let input = events.event_callback();
        let processing = Arc::downgrade(&events.inner);
        drop(events);
        let record = record(&Keys::generate(), 1, vec![]);
        input(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record.into()));
        assert!(processing.upgrade().is_some());
        drop(input);
        assert!(processing.upgrade().is_none());
    }

    #[test]
    fn ordinary_coordinate_deletion_removes_an_event_without_a_d_tag() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let target = record(&keys, 1, vec![]);
        events.accept(target.clone());
        changes.recv().unwrap();
        let coordinate = target.event().coordinate().unwrap();
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::coordinate(coordinate, None)])
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap()
            .into();
        events.accept(EventRecord::new(Arc::new(deletion), Default::default()));
        assert_eq!(changes.recv().unwrap().deletes, vec![target.id()]);
    }

    #[test]
    fn ephemeral_event_is_reported_but_never_reaches_the_cache() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let ephemeral: Event = EventBuilder::new(Kind::Custom(20001), "ephemeral")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let record = EventRecord::new(Arc::new(ephemeral), Default::default());
        events.accept(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record.clone().into()));
        // Reads through the cache's own synchronous path (which overlays anything still
        // unflushed), not the backend directly, so this does not race the writer thread.
        assert!(events.query(&[Filter::new().id(record.id())]).is_empty());
    }

    #[test]
    fn queried_record_keeps_its_expiry_deadline_after_backend_eviction() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(
            &keys,
            1,
            vec![Tag::expiration(Timestamp::from_secs(
                Timestamp::now().as_secs() + 1,
            ))],
        );
        backend
            .write(&CacheWrite {
                records: vec![old.clone()],
                latest: [(
                    old.event().coordinate().unwrap(),
                    Some(EventRank::of(old.event())),
                )]
                .into(),
                ..Default::default()
            })
            .unwrap();
        let (events, changes) = owner(backend.clone());
        assert_eq!(
            events.query(&[Filter::new().id(old.id())]),
            vec![old.clone().into()]
        );
        events.accept(record(&keys, 2, vec![]));
        assert!(changes.recv().unwrap().replaces.contains(&old.id()));
        backend
            .write(&CacheWrite {
                removed: [old.id()].into(),
                ..Default::default()
            })
            .unwrap();
        assert!(!backend.contains(&old.id()).unwrap());
        assert!(
            changes
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .deletes
                .contains(&old.id())
        );
    }

    #[test]
    fn ordinary_arrivals_only_check_the_exact_marker_and_submit_the_contribution() {
        struct NoHistory;
        impl EventCache for NoHistory {
            fn query(&self, _: &[Filter]) -> Vec<EventRecord> {
                panic!("ordinary input read events");
            }
            fn latest(&self, _: &Coordinate) -> Option<CoordinateState> {
                panic!("ordinary input read coordinate history");
            }
            fn versions(&self, _: &Coordinate) -> Option<Vec<EventRecord>> {
                panic!("ordinary input read coordinate versions");
            }
            fn is_deleted(&self, _: &EventId, _: &PublicKey) -> Option<bool> {
                Some(false)
            }
            fn write(&self, update: CacheWrite) {
                assert_eq!(update.records.len(), 1);
                assert!(update.latest.is_empty());
                assert!(update.deletions.is_empty());
            }
        }
        let (output, changes) = mpsc::channel();
        let events = FavaEvents::new(Arc::new(NoHistory));
        events.on_change(Arc::new(move |change| output.send(change).unwrap()));
        let event: Event = EventBuilder::new(Kind::TextNote, "ordinary")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let record = EventRecord::new(Arc::new(event), Default::default());
        for _ in 0..100 {
            events.accept(record.clone());
        }
        for _ in 0..100 {
            assert_eq!(
                changes.recv_timeout(Duration::from_secs(3)).unwrap().event,
                Some(record.clone().into())
            );
        }
    }

    #[test]
    fn deletion_before_targets_is_author_qualified_and_coordinate_cutoff_spares_newer() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_event = record(&alice, 1, vec![]);
        let bob_event = record(&bob, 1, vec![]);
        let coordinate = alice_event.event().coordinate().unwrap();
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([
                Tag::event(alice_event.id()),
                Tag::event(bob_event.id()),
                Tag::coordinate(coordinate.clone(), None),
            ])
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&alice)
            .unwrap()
            .into();
        events.accept(EventRecord::new(
            Arc::new(deletion.clone()),
            Default::default(),
        ));
        // Nothing is cached yet, so the deletion resolves to no IDs.
        let effect = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(effect.event.unwrap().event.id, deletion.id);
        assert!(effect.deletes.is_empty());
        // Alice's event is already deleted: nothing is emitted for it, so the next change is Bob's.
        events.accept(alice_event.clone());
        events.accept(bob_event.clone());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(bob_event.clone().into()));
        assert!(change.deletes.is_empty());
        let newer = record(&alice, 3, vec![]);
        events.accept(newer.clone());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(newer.clone().into()));
        assert!(change.deletes.is_empty());
        assert_eq!(
            events.query(&[Filter::new()
                .author(alice.public_key())
                .kind(Kind::Metadata)]),
            vec![newer.into()]
        );
        assert_eq!(
            events.query(&[Filter::new().id(bob_event.id())]),
            vec![bob_event.into()]
        );
    }

    #[test]
    fn deletion_after_arrivals_deletes_only_the_authors_events() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_event = record(&alice, 1, vec![]);
        let bob_event = record(&bob, 1, vec![]);
        events.accept(alice_event.clone());
        events.accept(bob_event.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::event(alice_event.id()), Tag::event(bob_event.id())])
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&alice)
            .unwrap()
            .into();
        events.accept(EventRecord::new(Arc::new(deletion), Default::default()));
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.deletes, vec![alice_event.id()]);
    }

    #[test]
    fn coordinate_deletion_resolves_to_the_current_version_only() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let v1 = record(&keys, 1, vec![]);
        let v2 = record(&keys, 3, vec![]);
        events.accept(v1.clone());
        events.accept(v2.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let deletion = |at| -> EventRecord {
            let event: Event = EventBuilder::new(Kind::EventDeletion, "")
                .tags([Tag::coordinate(v1.event().coordinate().unwrap(), None)])
                .custom_created_at(Timestamp::from_secs(at))
                .finalize(&keys)
                .unwrap()
                .into();
            EventRecord::new(Arc::new(event), Default::default())
        };
        // Older than the current version: no ID is deleted.
        events.accept(deletion(2));
        assert!(
            changes
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .deletes
                .is_empty()
        );
        events.accept(deletion(4));
        assert_eq!(
            changes
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .deletes,
            vec![v2.id()]
        );
        // The cache returns no deleted event, and the older version stays readable by ID,
        // as a live `ids` observation of it would keep it.
        assert!(events.query(&[Filter::new().id(v2.id())]).is_empty());
        assert!(
            events
                .query(&[Filter::new().kind(Kind::Metadata)])
                .is_empty()
        );
        assert_eq!(events.query(&[Filter::new().id(v1.id())]), vec![v1.into()]);
    }

    #[test]
    fn expired_arrival_is_not_emitted_but_keeps_its_effects() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![]);
        events.accept(old.clone());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        let expired = record(&keys, 2, vec![Tag::expiration(Timestamp::from_secs(1))]);
        events.accept(expired);
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(change.event.is_none());
        assert_eq!(change.replaces, vec![old.id()]);
        let plain = record(
            &Keys::generate(),
            1,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        );
        events.accept(plain);
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn querying_excluded_expired_event_does_not_reschedule_removal() {
        let expired = record(
            &Keys::generate(),
            1,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        );
        let cache = Arc::new(EventStore::new(
            SqliteStoreBackend::open(":memory:").unwrap(),
        ));
        cache.write(CacheWrite {
            records: vec![expired],
            ..Default::default()
        });
        let (output, changes) = mpsc::channel();
        let events = FavaEvents::new(cache);
        events.on_change(Arc::new(move |change| output.send(change).unwrap()));
        for _ in 0..10 {
            assert!(events.query(&[Filter::new()]).is_empty());
        }
        drop(events);
        assert!(matches!(
            changes.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    fn confirmed(record: &EventRecord) -> EventRecord {
        EventRecord::new(
            Arc::clone(record.event()),
            BTreeMap::from([(
                RelayUrl::parse("wss://relay.example").unwrap(),
                Some(Timestamp::from_secs(9)),
            )]),
        )
    }

    #[test]
    fn stopping_an_unconfirmed_event_removes_it_and_a_confirmed_one_stays() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let stop = events.stop_callback();
        let unconfirmed = record(&Keys::generate(), 1, vec![]);
        events.accept(unconfirmed.clone());
        changes.recv().unwrap();
        stop(unconfirmed.id());
        let removal = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(removal.event.is_none());
        assert_eq!(removal.deletes, vec![unconfirmed.id()]);
        assert!(events.query(&[Filter::new()]).is_empty());
        let kept = confirmed(&record(&Keys::generate(), 1, vec![]));
        events.accept(kept.clone());
        changes.recv().unwrap();
        stop(kept.id());
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
        assert_eq!(events.query(&[Filter::new()]), vec![kept.into()]);
    }

    #[test]
    fn stopped_replacement_gives_the_previous_version_back() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let previous = confirmed(&record(&keys, 1, vec![]));
        let replacement = record(&keys, 2, vec![]);
        events.accept(previous.clone());
        events.accept(replacement.clone());
        changes.recv().unwrap();
        changes.recv().unwrap();
        assert!(events.query(&[Filter::new().id(previous.id())]).len() == 1);
        events.stop_callback()(replacement.id());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(previous.clone().into()));
        assert!(!change.superseded);
        assert_eq!(change.deletes, vec![replacement.id()]);
        assert_eq!(
            events.query(&[Filter::new().kind(Kind::Metadata)]),
            vec![previous.into()]
        );
    }

    #[test]
    fn stopped_first_version_leaves_no_current_version_behind() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let stopped = record(&keys, 2, vec![]);
        events.accept(stopped.clone());
        changes.recv().unwrap();
        events.stop_callback()(stopped.id());
        changes.recv_timeout(Duration::from_secs(3)).unwrap();
        // An older version a relay sends afterwards is the current one, not superseded.
        let older = record(&keys, 1, vec![]);
        events.accept(older.clone());
        let change = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(change.event, Some(older.clone().into()));
        assert!(!change.superseded);
        assert_eq!(
            events.query(&[Filter::new().kind(Kind::Metadata)]),
            vec![older.into()]
        );
    }

    #[test]
    fn stopped_deletion_lets_its_targets_back_in() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let target = record(&keys, 1, vec![]);
        let coordinate = target.event().coordinate().unwrap();
        events.accept(target.clone());
        changes.recv().unwrap();
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::event(target.id()), Tag::coordinate(coordinate, None)])
            .custom_created_at(Timestamp::from_secs(3))
            .finalize(&keys)
            .unwrap()
            .into();
        let deletion = EventRecord::new(Arc::new(deletion), Default::default());
        events.accept(deletion.clone());
        assert_eq!(changes.recv().unwrap().deletes, vec![target.id()]);
        // While the deletion stands, the target and a version before its cutoff are rejected.
        let between = record(&keys, 2, vec![]);
        events.accept(target.clone());
        events.accept(between.clone());
        assert!(changes.recv_timeout(Duration::from_millis(300)).is_err());
        events.stop_callback()(deletion.id());
        let removal = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(removal.deletes, vec![deletion.id()]);
        events.accept(target.clone());
        assert_eq!(changes.recv().unwrap().event, Some(target.into()));
        events.accept(between.clone());
        assert_eq!(changes.recv().unwrap().event, Some(between.into()));
    }

    #[test]
    fn delivery_and_query_share_one_copy_of_a_live_event() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let record = record(&Keys::generate(), 1, vec![]);
        events.accept(record.clone());
        let delivered = changes.recv().unwrap().event.unwrap().event;
        let queried = events.query(&[Filter::new().id(record.id())]);
        assert!(Arc::ptr_eq(&delivered, &queried[0].event));
        // A repeat from another relay carries a different copy; the live one is delivered.
        let repeat = EventRecord::new(
            Arc::new((**record.event()).clone()),
            [(RelayUrl::parse("wss://r.example").unwrap(), None)].into(),
        );
        events.accept(repeat);
        let again = changes.recv().unwrap().event.unwrap().event;
        assert!(Arc::ptr_eq(&delivered, &again));
        assert!(Arc::ptr_eq(
            &delivered,
            &events.event(&record.id()).unwrap()
        ));
    }

    #[test]
    fn an_event_nobody_holds_is_not_kept_alive_by_the_map() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let ephemeral: Event = EventBuilder::new(Kind::Custom(20_000), "")
            .finalize(&keys)
            .unwrap()
            .into();
        let id = ephemeral.id;
        events.accept(EventRecord::new(Arc::new(ephemeral), Default::default()));
        let delivered = changes.recv().unwrap().event.unwrap().event;
        assert!(events.event(&id).is_some());
        drop(delivered);
        assert!(events.event(&id).is_none());
    }

    #[test]
    fn a_signed_arrival_replaces_a_live_unsigned_copy() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let signed = record(&Keys::generate(), 1, vec![]);
        let mut unsigned = (**signed.event()).clone();
        unsigned.sig = None;
        events.accept(EventRecord::new(Arc::new(unsigned), Default::default()));
        let first = changes.recv().unwrap().event.unwrap().event;
        assert!(first.sig.is_none());
        events.accept(signed.clone());
        let second = changes.recv().unwrap().event.unwrap().event;
        assert!(second.sig.is_some());
        assert!(Arc::ptr_eq(&second, &events.event(&signed.id()).unwrap()));
        // An unsigned repeat afterwards gets the signed copy.
        let mut unsigned = (**signed.event()).clone();
        unsigned.sig = None;
        events.accept(EventRecord::new(Arc::new(unsigned), Default::default()));
        let third = changes.recv().unwrap().event.unwrap().event;
        assert!(Arc::ptr_eq(&second, &third));
    }

    #[test]
    fn a_deletion_reaches_a_live_event_the_cache_does_not_hold() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let ephemeral: Event = EventBuilder::new(Kind::Custom(20_000), "")
            .finalize(&keys)
            .unwrap()
            .into();
        let id = ephemeral.id;
        events.accept(EventRecord::new(Arc::new(ephemeral), Default::default()));
        let _held = changes.recv().unwrap().event.unwrap().event;
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::event(id)])
            .finalize(&keys)
            .unwrap()
            .into();
        events.accept(EventRecord::new(Arc::new(deletion), Default::default()));
        assert_eq!(changes.recv().unwrap().deletes, vec![id]);
    }
}
