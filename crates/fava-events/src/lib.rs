//! Shared event interpretation with background input processing.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventChangeCallback, EventRank, EventRecord,
    EventRecordCallback, EventWithRelays, deletion_targets, expired, select_records,
};
use fava_event_store::{CacheWrite, EventCache};
use fava_publications::FavaPublications;
use nostr::prelude::{Coordinate, EventId, Filter, Timestamp};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

/// Decides which event is current for a coordinate and reports NIP-09 deletion and
/// NIP-40 expiration. `FavaEvents` is cheap to `Clone`: every clone shares the
/// same cache, change callback and background processing worker.
#[derive(Clone)]
pub struct FavaEvents {
    inner: Arc<Inner>,
    publications: FavaPublications,
}
struct Inner {
    cache: Arc<dyn EventCache>,
    input: mpsc::Sender<Input>,
    output: Arc<OnceLock<EventChangeCallback>>,
}

/// Matching events and relay URLs, with the resolved decisions constraining their selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryResult {
    pub events: Vec<EventWithRelays>,
    pub replaced: BTreeSet<EventId>,
    pub removed: BTreeSet<EventId>,
}
enum Input {
    Record(EventRecord),
    Expirations(Vec<(EventId, Timestamp)>),
}
struct Worker {
    cache: Arc<dyn EventCache>,
    output: Arc<OnceLock<EventChangeCallback>>,
    deadlines: BTreeMap<Timestamp, BTreeSet<EventId>>,
}

impl FavaEvents {
    /// Installs publication and cache reads once, then starts one worker for incoming
    /// records and expiry deadlines. Resolved changes reach the callback installed by
    /// [`FavaEvents::on_change`].
    pub fn new(publications: FavaPublications, cache: Arc<dyn EventCache>) -> Self {
        let (input, receiver) = mpsc::channel();
        let output = Arc::new(OnceLock::new());
        let worker = Worker {
            cache: Arc::clone(&cache),
            output: Arc::clone(&output),
            deadlines: BTreeMap::new(),
        };
        let inner = Arc::new(Inner {
            cache,
            input,
            output,
        });
        std::thread::spawn(move || worker.run(receiver));
        Self {
            inner,
            publications,
        }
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
    /// state without retaining this handle's publication read dependency.
    pub fn event_callback(&self) -> EventRecordCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |record| inner.send(Input::Record(record)))
    }

    /// Queries the installed cache and publications, resolves event relationships,
    /// and returns matching current events, newest first.
    /// Explicit ids retain replaced events; deletion and expiry still apply.
    pub fn query(&self, filters: &[Filter]) -> QueryResult {
        let cached = self.inner.cache.query(filters);
        let additional = self.publications.query(&[Filter::new()]);
        let mut records: Vec<_> = cached
            .into_iter()
            .chain(additional.iter().cloned())
            .collect();
        let (replaced, removed) = match decisions(self.inner.cache.as_ref(), &records) {
            Some(decisions) => decisions,
            None => {
                // A failed cache contribution must not contaminate unfinished publication state.
                records = additional;
                let targets: Vec<_> = records
                    .iter()
                    .flat_map(|r| deletion_targets(r.event()))
                    .collect();
                let removed = records
                    .iter()
                    .filter(|r| targets.iter().any(|target| target.applies(r.event())))
                    .map(EventRecord::id)
                    .collect();
                (BTreeSet::new(), removed)
            }
        };
        let records = select_records(records, filters, None, &replaced, &removed);
        let expirations = expirations(&records);
        if !expirations.is_empty() {
            self.inner.send(Input::Expirations(expirations));
        }
        QueryResult {
            events: records.into_iter().map(EventWithRelays::from).collect(),
            replaced,
            removed,
        }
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
                Ok(Input::Expirations(expirations)) => self.schedule(expirations),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn accept(&mut self, record: EventRecord) {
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
                latest.insert(coordinate, winner);
            }
            let deletions = deletion_targets(event);
            let mut deletes = BTreeSet::new();
            for target in &deletions {
                match target {
                    DeletionTarget::Id { id, author } => {
                        // Targets the cache does not hold are recorded as markers only.
                        deletes.extend(
                            self.cache
                                .query(&[Filter::new().id(*id)])
                                .into_iter()
                                .filter(|r| r.event().pubkey == *author)
                                .map(|r| r.id()),
                        );
                    }
                    DeletionTarget::Coordinate { coordinate, before } => {
                        // Only the current version is deleted; older versions stay readable by id.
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

fn decisions(
    cache: &dyn EventCache,
    records: &[EventRecord],
) -> Option<(BTreeSet<EventId>, BTreeSet<EventId>)> {
    let mut states = BTreeMap::<Coordinate, CoordinateState>::new();
    let mut removed = BTreeSet::new();
    let mut targets = Vec::new();
    for record in records {
        let event = record.event();
        if cache.is_deleted(&event.id, &event.pubkey)? {
            removed.insert(event.id);
        }
        targets.extend(deletion_targets(event));
        if let Some(coordinate) = event.coordinate() {
            if !states.contains_key(&coordinate) {
                states.insert(coordinate.clone(), cache.latest(&coordinate)?);
            }
            let state = states.get_mut(&coordinate).unwrap();
            let incoming = EventRank::of(event);
            if state.latest.is_none_or(|rank| incoming.newer_than(rank)) {
                state.latest = Some(incoming);
            }
        }
    }
    let mut replaced = BTreeSet::new();
    for record in records {
        let event = record.event();
        if targets.iter().any(|target| target.applies(event)) {
            removed.insert(event.id);
        }
        if let Some(state) = event
            .coordinate()
            .and_then(|coordinate| states.get(&coordinate))
        {
            if state
                .latest
                .is_some_and(|rank| rank.newer_than(EventRank::of(event)))
            {
                replaced.insert(event.id);
            }
            if state
                .deleted_before
                .is_some_and(|at| event.created_at <= at)
            {
                removed.insert(event.id);
            }
        }
    }
    Some((replaced, removed))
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
    use fava_event_model::Event;
    use fava_event_store::{EventStore, StoreBackend};
    use fava_event_store_sqlite::SqliteStoreBackend;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag};
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct MemoryPublications(Arc<Mutex<Vec<PublicationRecord>>>);
    impl PublicationStore for MemoryPublications {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }
    fn publications(records: &[EventRecord]) -> FavaPublications {
        let publications = FavaPublications::open(MemoryPublications::default()).unwrap();
        for record in records {
            publications
                .publish(record.clone(), Default::default())
                .unwrap();
        }
        publications
    }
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
        let events = FavaEvents::new(publications(&[]), cache);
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
        let events = FavaEvents::new(
            publications(&[]),
            Arc::new(GatedCache {
                cache: Arc::new(EventStore::new(
                    SqliteStoreBackend::open(":memory:").unwrap(),
                )),
                entered,
                release: Mutex::new(gate),
            }),
        );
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
        let events = FavaEvents::new(
            publications(&[]),
            Arc::new(EventStore::new(
                SqliteStoreBackend::open(":memory:").unwrap(),
            )),
        );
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
        assert_eq!(result.unwrap().events, vec![first.into()]);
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

    #[derive(Clone)]
    struct GatedBackend {
        gate: Arc<Mutex<mpsc::Receiver<()>>>,
        fail_metadata: bool,
    }

    impl StoreBackend for GatedBackend {
        type Error = std::io::Error;

        fn write(&self, _: &CacheWrite) -> Result<(), Self::Error> {
            let _ = self.gate.lock().unwrap().recv();
            Ok(())
        }

        fn read(&self, _: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            Ok(Vec::new())
        }

        fn latest(&self, _: &Coordinate) -> Result<CoordinateState, Self::Error> {
            if self.fail_metadata {
                Err(std::io::Error::other("metadata read failed"))
            } else {
                Ok(CoordinateState::default())
            }
        }

        fn is_deleted(&self, _: &EventId, _: &PublicKey) -> Result<bool, Self::Error> {
            if self.fail_metadata {
                Err(std::io::Error::other("metadata read failed"))
            } else {
                Ok(false)
            }
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Ok(false)
        }
    }

    fn query_with_blocked_write(
        fail_metadata: bool,
    ) -> (EventRecord, EventRecord, EventRecord, QueryResult) {
        let (release, gate) = mpsc::channel();
        let cache = Arc::new(EventStore::new(GatedBackend {
            gate: Arc::new(Mutex::new(gate)),
            fail_metadata,
        }));
        let cached = record(&Keys::generate(), 1, vec![]);
        cache.write(CacheWrite {
            records: vec![cached.clone()],
            ..Default::default()
        });
        assert_eq!(cache.query(&[Filter::new()]), vec![cached.clone()]);
        if !fail_metadata {
            assert_eq!(
                cache.latest(&cached.event().coordinate().unwrap()),
                Some(CoordinateState::default())
            );
        }

        let keys = Keys::generate();
        let additional = record(&keys, 2, vec![]);
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .custom_created_at(Timestamp::from_secs(3))
            .finalize(&keys)
            .unwrap()
            .into();
        let deletion = EventRecord::new(Arc::new(deletion), Default::default());
        let events = FavaEvents::new(publications(&[additional.clone(), deletion.clone()]), cache);
        let result = events.query(&[Filter::new()]);
        drop(release);
        (cached, additional, deletion, result)
    }

    #[test]
    fn failed_metadata_read_drops_unflushed_cache_records_but_keeps_additional_records() {
        let (cached, additional, deletion, result) = query_with_blocked_write(true);
        assert!(!result.events.contains(&cached.into()));
        assert!(result.events.contains(&additional.into()));
        assert!(result.events.contains(&deletion.into()));
        assert!(result.replaced.is_empty());
    }

    #[test]
    fn successful_unknown_metadata_keeps_unflushed_cache_records() {
        let (cached, additional, _, result) = query_with_blocked_write(false);
        assert!(result.events.contains(&cached.into()));
        assert!(result.events.contains(&additional.into()));
    }

    #[test]
    fn failed_metadata_read_keeps_unsigned_additional_record_without_cache_enrichment() {
        let (release, gate) = mpsc::channel();
        let cache = Arc::new(EventStore::new(GatedBackend {
            gate: Arc::new(Mutex::new(gate)),
            fail_metadata: true,
        }));
        let signed = record(&Keys::generate(), 1, vec![]);
        let mut unsigned = (**signed.event()).clone();
        unsigned.sig = None;
        let unsigned = EventRecord::new(Arc::new(unsigned), Default::default());
        let signed = EventRecord::new(
            Arc::clone(signed.event()),
            BTreeMap::from([(
                RelayUrl::parse("wss://cache.example").unwrap(),
                Some(Timestamp::from_secs(2)),
            )]),
        );
        cache.write(CacheWrite {
            records: vec![signed],
            ..Default::default()
        });
        let events = FavaEvents::new(publications(std::slice::from_ref(&unsigned)), cache.clone());
        let result = events.query(&[Filter::new()]);
        assert_eq!(result.events, vec![unsigned.into()]);
        assert!(result.replaced.is_empty());
        assert!(result.removed.is_empty());
        assert_eq!(cache.status().read_failures, 1);
        drop(release);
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
        assert!(
            events
                .query(&[Filter::new().hashtag("rust")])
                .events
                .is_empty()
        );
        assert_eq!(
            events
                .query(&[
                    Filter::new().kind(Kind::Metadata).limit(1),
                    Filter::new().id(old.id()),
                ],)
                .events,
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
        assert!(
            events
                .query(&[Filter::new().id(old.id())])
                .events
                .is_empty()
        );
    }

    #[test]
    fn cold_cache_winner_survives_stale_input_and_retains_named_event() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![]);
        let new = record(&keys, 2, vec![]);
        let coordinate = new.event().coordinate().unwrap();
        backend
            .write(&CacheWrite {
                records: vec![new.clone()],
                latest: [(coordinate, EventRank::of(new.event()))].into(),
                ..Default::default()
            })
            .unwrap();
        let (events, changes) = owner(backend);
        events.accept(old.clone());
        let late = changes.recv().unwrap();
        assert_eq!(late.event, Some(old.clone().into()));
        assert!(late.superseded);
        assert!(late.replaces.is_empty());
        let result = events.query(&[Filter::new().id(old.id())]);
        assert_eq!(result.events, vec![old.into()]);
        assert!(result.replaced.contains(&result.events[0].event.id));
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
        events.accept(unsigned.clone());
        assert_eq!(changes.recv().unwrap().event, Some(unsigned.clone().into()));
        events.accept(unsigned.clone());
        assert_eq!(changes.recv().unwrap().event, Some(unsigned.into()));
        let result = events.query(&[Filter::new()]);
        assert_eq!(result.events, vec![confirmed.into()]);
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
        assert!(
            events
                .query(&[Filter::new().id(record.id())])
                .events
                .is_empty()
        );
    }

    #[test]
    fn query_includes_records_from_the_installed_publications() {
        let record = record(&Keys::generate(), 1, vec![]);
        let events = FavaEvents::new(
            publications(std::slice::from_ref(&record)),
            Arc::new(EventStore::new(
                SqliteStoreBackend::open(":memory:").unwrap(),
            )),
        );
        let result = events.query(&[Filter::new()]);
        assert_eq!(result.events, vec![record.into()]);
    }

    #[test]
    fn restored_publications_resolve_nonmatching_replacements_and_deletions_without_replay() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![Tag::hashtag("rust")]);
        let new = record(&keys, 2, vec![Tag::hashtag("other")]);
        let target: Event = EventBuilder::new(Kind::TextNote, "deleted")
            .finalize(&keys)
            .unwrap()
            .into();
        let target = EventRecord::new(Arc::new(target), Default::default());
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(target.id()))
            .finalize(&keys)
            .unwrap()
            .into();
        backend
            .write(&CacheWrite {
                records: vec![old.clone(), target.clone()],
                ..Default::default()
            })
            .unwrap();
        let store = MemoryPublications::default();
        let publications = FavaPublications::open(store.clone()).unwrap();
        publications
            .publish(new.clone(), Default::default())
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(deletion), Default::default()),
                Default::default(),
            )
            .unwrap();
        drop(publications);

        let publications = FavaPublications::open(store).unwrap();
        let (sender, received) = mpsc::channel();
        let events = FavaEvents::new(publications.clone(), Arc::new(EventStore::new(backend)));
        events.on_change(Arc::new(move |change| sender.send(change).unwrap()));
        publications.on_event(events.event_callback());
        assert!(received.try_recv().is_err());
        assert!(
            events
                .query(&[Filter::new().hashtag("rust")])
                .events
                .is_empty()
        );
        assert!(
            events
                .query(&[Filter::new().kind(Kind::TextNote)])
                .events
                .is_empty()
        );
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn producer_input_retains_processing_without_a_publication_cycle() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let publications = events.publications.clone();
        let input = events.event_callback();
        publications.on_event(Arc::clone(&input));
        let processing = Arc::downgrade(&events.inner);
        drop(events);
        let record = record(&Keys::generate(), 1, vec![]);
        input(record.clone());
        assert_eq!(changes.recv().unwrap().event, Some(record.clone().into()));
        publications.publish(record, Default::default()).unwrap();
        assert!(changes.recv().unwrap().event.is_some());
        drop(input);
        assert!(processing.upgrade().is_some());
        drop(publications);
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
        assert!(
            events
                .query(&[Filter::new().id(record.id())])
                .events
                .is_empty()
        );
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
                    EventRank::of(old.event()),
                )]
                .into(),
                ..Default::default()
            })
            .unwrap();
        let (events, changes) = owner(backend.clone());
        assert_eq!(
            events.query(&[Filter::new().id(old.id())]).events,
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
        let events = FavaEvents::new(publications(&[]), Arc::new(NoHistory));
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
            events
                .query(&[Filter::new()
                    .author(alice.public_key())
                    .kind(Kind::Metadata)])
                .events,
            vec![newer.into()]
        );
        assert_eq!(
            events.query(&[Filter::new().id(bob_event.id())]).events,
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
    fn querying_excluded_expired_publication_does_not_reschedule_removal() {
        let expired = record(
            &Keys::generate(),
            1,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        );
        let (output, changes) = mpsc::channel();
        let events = FavaEvents::new(
            publications(&[expired]),
            Arc::new(EventStore::new(
                SqliteStoreBackend::open(":memory:").unwrap(),
            )),
        );
        events.on_change(Arc::new(move |change| output.send(change).unwrap()));
        for _ in 0..10 {
            assert!(events.query(&[Filter::new()]).events.is_empty());
        }
        drop(events);
        assert!(matches!(
            changes.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}
