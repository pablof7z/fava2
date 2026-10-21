//! Shared event facts and synchronous producer input.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    EventChange, EventChangeCallback, EventFacts, EventLookup, EventRecord, EventRecordCallback,
    deletes, expired, replaces, select_records,
};
use fava_event_store::{CacheRead, CacheWrite, EventCache, merge_facts};
use fava_publications::FavaPublications;
use nostr::prelude::{EventId, Filter, Kind, Timestamp};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

/// Decides which body is current for a coordinate and reports NIP-09 deletion and
/// NIP-40 expiration. `FavaEvents` is cheap to `Clone`: every clone shares the
/// same cache, output callback and background expiry thread.
#[derive(Clone)]
pub struct FavaEvents {
    inner: Arc<Inner>,
    publications: FavaPublications,
}
struct Inner {
    changes: Mutex<()>,
    cache: Arc<dyn EventCache>,
    output: EventChangeCallback,
    expiry: Arc<Expiry>,
}
#[derive(Default)]
struct Expiry {
    deadlines: Mutex<BTreeMap<EventId, Timestamp>>,
    changed: Condvar,
}

impl FavaEvents {
    /// Installs publication and cache reads and the output callback once, then starts
    /// the background expiry thread.
    pub fn new(
        publications: FavaPublications,
        cache: Arc<dyn EventCache>,
        on_change: EventChangeCallback,
    ) -> Self {
        let expiry = Arc::new(Expiry::default());
        let inner = Arc::new(Inner {
            changes: Mutex::new(()),
            cache,
            output: on_change,
            expiry: Arc::clone(&expiry),
        });
        std::thread::spawn({
            let owner = Arc::downgrade(&inner);
            move || expiry_worker(expiry, owner)
        });
        Self {
            inner,
            publications,
        }
    }

    /// Applies an arrival's event facts and announces its record and relationship changes.
    /// Cache updates precede the output callback; no fava-events lock spans that callback.
    pub fn accept(&self, record: EventRecord) {
        self.inner.accept(record);
    }

    /// Supplies the same record input to every producer. The callback retains processing
    /// state without retaining this handle's publication read dependency.
    pub fn event_callback(&self) -> EventRecordCallback {
        let inner = Arc::clone(&self.inner);
        Arc::new(move |record| inner.accept(record))
    }

    /// Queries the installed cache and publications, resolves event relationships,
    /// and returns matching current events, newest first.
    /// Explicit ids retain replaced bodies; deletion and expiry still apply.
    pub fn query(&self, filters: &[Filter]) -> CacheRead {
        let mut records = self.inner.cache.query(filters);
        let additional = self.publications.query(&[Filter::new()]);
        let lookup = EventLookup {
            ids: additional.iter().map(EventRecord::id).collect(),
            coordinates: records
                .iter()
                .chain(&additional)
                .filter_map(|r| r.event().coordinate())
                .collect(),
        };
        let mut facts = match self.inner.cache.read_facts(&lookup) {
            Some(facts) => facts,
            None => {
                records.clear();
                EventFacts::default()
            }
        };
        for record in &additional {
            if let Some(coordinate) = record.event().coordinate() {
                let mut incoming = EventFacts::default();
                incoming
                    .latest_versions
                    .insert(coordinate, Arc::clone(record.event()));
                merge_facts(&mut facts, &incoming);
            }
            if record.event().kind == Kind::EventDeletion {
                let mut incoming = EventFacts::default();
                incoming.deletions.push(Arc::clone(record.event()));
                merge_facts(&mut facts, &incoming);
            }
        }
        records.extend(additional);
        self.inner.schedule(&records);
        let records = select_records(records, facts.clone(), filters, None, None);
        CacheRead { records, facts }
    }
}

impl Inner {
    fn accept(&self, record: EventRecord) {
        let change = {
            let _change = self.changes.lock().expect("event changes lock poisoned");
            let event = record.event();
            let mut lookup = EventLookup {
                ids: BTreeSet::new(),
                coordinates: event.coordinate().into_iter().collect(),
            };
            if event.kind == Kind::EventDeletion {
                lookup.ids.extend(event.tags.event_ids());
                lookup.coordinates.extend(event.tags.coordinates());
            }
            let known = self.cache.read_facts(&lookup).unwrap_or_default();

            let mut facts = EventFacts::default();
            let mut replaced = BTreeSet::new();
            if let Some(coordinate) = record.event().coordinate() {
                let latest = match known.latest_versions.get(&coordinate) {
                    Some(latest) if replaces(latest, record.event()) => {
                        replaced.insert(record.id());
                        Arc::clone(latest)
                    }
                    Some(latest) if replaces(record.event(), latest) => {
                        replaced.insert(latest.id);
                        Arc::clone(record.event())
                    }
                    _ => Arc::clone(record.event()),
                };
                facts.latest_versions.insert(coordinate, latest);
            }
            let mut removed = BTreeSet::new();
            if record.event().kind == Kind::EventDeletion {
                facts.deletions.push(Arc::clone(record.event()));
                let mut candidates = known.events.values().cloned().collect::<Vec<_>>();
                for coordinate in record.event().tags.coordinates() {
                    let mut filter = Filter::new()
                        .author(coordinate.public_key)
                        .kind(coordinate.kind);
                    if coordinate.kind.is_addressable() {
                        filter = filter.identifier(coordinate.identifier);
                    }
                    candidates.extend(
                        self.cache
                            .query(&[filter])
                            .into_iter()
                            .map(|r| Arc::clone(r.event())),
                    );
                }
                removed.extend(
                    candidates
                        .iter()
                        .filter(|target| deletes(record.event(), target))
                        .map(|e| e.id),
                );
            }
            if expired(record.event(), Timestamp::now())
                || known
                    .deletions
                    .iter()
                    .any(|deletion| deletes(deletion, record.event()))
            {
                removed.insert(record.id());
            }
            self.schedule(std::slice::from_ref(&record));
            self.cache.write(CacheWrite {
                records: vec![record.clone()],
                facts,
                removed: removed.clone(),
            });
            // Expired deletion/replacement records still carry causal facts.
            EventChange {
                event: Some(record),
                replaced,
                removed,
            }
        };
        (self.output)(change);
    }

    fn schedule(&self, records: &[EventRecord]) {
        let mut deadlines = self
            .expiry
            .deadlines
            .lock()
            .expect("event expiry lock poisoned");
        for record in records {
            if let Some(at) = record.event().tags.expiration() {
                deadlines.insert(
                    record.id(),
                    Timestamp::from_secs(at.as_secs().saturating_add(1)),
                );
            }
        }
        self.expiry.changed.notify_one();
    }

    fn expire(&self) {
        let removed = {
            let _change = self.changes.lock().expect("event changes lock poisoned");
            let now = Timestamp::now();
            let mut deadlines = self
                .expiry
                .deadlines
                .lock()
                .expect("event expiry lock poisoned");
            let removed: BTreeSet<_> = deadlines
                .iter()
                .filter(|(_, at)| **at <= now)
                .map(|(id, _)| *id)
                .collect();
            deadlines.retain(|id, _| !removed.contains(id));
            if !removed.is_empty() {
                self.cache.write(CacheWrite {
                    removed: removed.clone(),
                    ..Default::default()
                });
            }
            removed
        };
        if !removed.is_empty() {
            (self.output)(EventChange {
                removed,
                ..Default::default()
            });
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let _deadlines = self
            .expiry
            .deadlines
            .lock()
            .expect("event expiry lock poisoned");
        self.expiry.changed.notify_one();
    }
}

fn expiry_worker(expiry: Arc<Expiry>, owner: Weak<Inner>) {
    loop {
        let deadlines = expiry.deadlines.lock().expect("event expiry lock poisoned");
        if owner.strong_count() == 0 {
            return;
        }
        match deadlines.values().min().copied() {
            None => {
                drop(
                    expiry
                        .changed
                        .wait(deadlines)
                        .expect("event expiry lock poisoned"),
                );
            }
            Some(at) => {
                let now = Timestamp::now();
                if at > now {
                    drop(
                        expiry
                            .changed
                            .wait_timeout(
                                deadlines,
                                Duration::from_secs(at.as_secs() - now.as_secs()),
                            )
                            .expect("event expiry lock poisoned"),
                    );
                } else {
                    drop(deadlines);
                    let Some(inner) = owner.upgrade() else {
                        return;
                    };
                    inner.expire();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use fava_event_store::{EventStore, StoreBackend};
    use fava_event_store_sqlite::SqliteStoreBackend;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, RelayUrl, Tag};
    use std::sync::mpsc;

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
        (
            FavaEvents::new(
                publications(&[]),
                cache,
                Arc::new(move |change| {
                    sender.send(change).unwrap();
                }),
            ),
            receiver,
        )
    }

    #[derive(Clone)]
    struct GatedBackend {
        gate: Arc<Mutex<mpsc::Receiver<()>>>,
        fail_facts: bool,
    }

    impl StoreBackend for GatedBackend {
        type Error = std::io::Error;

        fn write(&self, _: &[EventRecord], _: &EventFacts) -> Result<(), Self::Error> {
            let _ = self.gate.lock().unwrap().recv();
            Ok(())
        }

        fn read(&self, _: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            Ok(Vec::new())
        }

        fn read_facts(&self, _: &EventLookup) -> Result<EventFacts, Self::Error> {
            if self.fail_facts {
                Err(std::io::Error::other("facts read failed"))
            } else {
                Ok(EventFacts::default())
            }
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Ok(0)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn remove(&self, _: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    fn query_with_blocked_write(
        fail_facts: bool,
    ) -> (EventRecord, EventRecord, EventRecord, CacheRead) {
        let (release, gate) = mpsc::channel();
        let cache = Arc::new(EventStore::new(GatedBackend {
            gate: Arc::new(Mutex::new(gate)),
            fail_facts,
        }));
        let cached = record(&Keys::generate(), 1, vec![]);
        cache.write(CacheWrite {
            records: vec![cached.clone()],
            ..Default::default()
        });
        assert_eq!(cache.query(&[Filter::new()]), vec![cached.clone()]);
        if !fail_facts {
            assert_eq!(
                cache.read_facts(&EventLookup::default()),
                Some(EventFacts::default())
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
        let events = FavaEvents::new(
            publications(&[additional.clone(), deletion.clone()]),
            cache,
            Arc::new(|_| {}),
        );
        let result = events.query(&[Filter::new()]);
        drop(release);
        (cached, additional, deletion, result)
    }

    #[test]
    fn failed_fact_read_drops_unflushed_cache_records_but_keeps_additional_facts() {
        let (cached, additional, deletion, result) = query_with_blocked_write(true);
        assert!(!result.records.contains(&cached));
        assert!(result.records.contains(&additional));
        assert!(result.records.contains(&deletion));
        assert!(
            !result
                .facts
                .latest_versions
                .contains_key(&cached.event().coordinate().unwrap())
        );
        assert_eq!(
            result.facts.latest_versions[&additional.event().coordinate().unwrap()].id,
            additional.id()
        );
        assert!(result.facts.deletions.iter().any(|d| d.id == deletion.id()));
    }

    #[test]
    fn successful_empty_fact_read_keeps_unflushed_cache_records() {
        let (cached, additional, _, result) = query_with_blocked_write(false);
        assert!(result.records.contains(&cached));
        assert!(result.records.contains(&additional));
    }

    #[test]
    fn failed_fact_read_keeps_unsigned_additional_record_without_cache_enrichment() {
        let (release, gate) = mpsc::channel();
        let cache = Arc::new(EventStore::new(GatedBackend {
            gate: Arc::new(Mutex::new(gate)),
            fail_facts: true,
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
        let events = FavaEvents::new(
            publications(std::slice::from_ref(&unsigned)),
            cache.clone(),
            Arc::new(|_| {}),
        );
        let result = events.query(&[Filter::new()]);
        assert_eq!(result.records, vec![unsigned]);
        assert!(result.facts.events.is_empty());
        assert!(result.facts.relays.is_empty());
        assert_eq!(cache.status().read_failures, 1);
        drop(release);
    }

    #[test]
    fn query_combines_matching_records_and_applies_replacement_and_limits() {
        let (events, _changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![Tag::hashtag("rust")]);
        let new = record(&keys, 2, vec![Tag::hashtag("other")]);
        let newest = record(&Keys::generate(), 3, vec![]);
        events.accept(old.clone());
        events.accept(new.clone());
        events.accept(newest.clone());
        assert!(
            events
                .query(&[Filter::new().hashtag("rust")])
                .records
                .is_empty()
        );
        assert_eq!(
            events
                .query(&[
                    Filter::new().kind(Kind::Metadata).limit(1),
                    Filter::new().id(old.id()),
                ],)
                .records,
            vec![newest, old.clone()]
        );
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::event(old.id())])
            .custom_created_at(Timestamp::from_secs(4))
            .finalize(&keys)
            .unwrap()
            .into();
        events.accept(EventRecord::new(Arc::new(deletion), Default::default()));
        assert!(
            events
                .query(&[Filter::new().id(old.id())])
                .records
                .is_empty()
        );
    }

    #[test]
    fn cold_cache_winner_survives_stale_input_and_retains_named_body() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(&keys, 1, vec![]);
        let new = record(&keys, 2, vec![]);
        let coordinate = new.event().coordinate().unwrap();
        let mut facts = EventFacts::default();
        facts
            .latest_versions
            .insert(coordinate.clone(), Arc::clone(new.event()));
        backend.write(std::slice::from_ref(&new), &facts).unwrap();
        let (events, changes) = owner(backend);
        events.accept(old.clone());
        assert_eq!(changes.recv().unwrap().replaced, BTreeSet::from([old.id()]));
        let result = events.query(&[Filter::new().id(old.id())]);
        assert_eq!(result.records, vec![old]);
        assert_eq!(result.facts.latest_versions[&coordinate].id, new.id());
    }

    #[test]
    fn same_id_arrivals_contribute_signature_and_observed_relay() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let signed = record(&Keys::generate(), 1, vec![]);
        let mut body = (**signed.event()).clone();
        body.sig = None;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = EventRecord::new(Arc::new(body), BTreeMap::from([(relay.clone(), None)]));
        events.accept(unsigned.clone());
        changes.recv().unwrap();
        let confirmed = EventRecord::new(
            Arc::clone(signed.event()),
            BTreeMap::from([(relay.clone(), Some(Timestamp::from_secs(3)))]),
        );
        events.accept(confirmed.clone());
        assert_eq!(changes.recv().unwrap().event, Some(confirmed.clone()));
        events.accept(unsigned.clone());
        assert_eq!(changes.recv().unwrap().event, Some(unsigned.clone()));
        events.accept(unsigned.clone());
        assert_eq!(changes.recv().unwrap().event, Some(unsigned));
        let result = events.query(&[Filter::new()]);
        assert_eq!(result.records, vec![confirmed]);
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
        assert_eq!(changes.recv().unwrap().event, Some(record.clone()));
        let expired = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(expired.removed, BTreeSet::from([record.id()]));
        assert!(
            events
                .query(&[Filter::new().id(record.id())])
                .records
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
            Arc::new(|_| {}),
        );
        let result = events.query(&[Filter::new()]);
        assert_eq!(result.records, vec![record]);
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
            .write(&[old.clone(), target.clone()], &EventFacts::default())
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
        let events = FavaEvents::new(
            publications.clone(),
            Arc::new(EventStore::new(backend)),
            Arc::new(move |change| sender.send(change).unwrap()),
        );
        publications.on_event(events.event_callback());
        assert!(received.try_recv().is_err());
        assert!(
            events
                .query(&[Filter::new().hashtag("rust")])
                .records
                .is_empty()
        );
        assert!(
            events
                .query(&[Filter::new().kind(Kind::TextNote)])
                .records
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
        assert_eq!(changes.recv().unwrap().event, Some(record.clone()));
        publications.publish(record, Default::default()).unwrap();
        assert!(changes.recv().unwrap().event.is_some());
        drop(input);
        assert!(processing.upgrade().is_some());
        drop(publications);
        assert!(processing.upgrade().is_none());
    }

    #[test]
    fn ordinary_coordinate_deletion_removes_a_body_without_a_d_tag() {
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
        assert_eq!(
            changes.recv().unwrap().removed,
            BTreeSet::from([target.id()])
        );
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
        assert_eq!(changes.recv().unwrap().event, Some(record.clone()));
        // Reads through the cache's own synchronous path (which overlays anything still
        // unflushed), not the backend directly, so this does not race the writer thread.
        assert!(
            events
                .query(&[Filter::new().id(record.id())])
                .records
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
        let mut facts = EventFacts::default();
        facts
            .latest_versions
            .insert(old.event().coordinate().unwrap(), Arc::clone(old.event()));
        backend.write(std::slice::from_ref(&old), &facts).unwrap();
        let (events, changes) = owner(backend.clone());
        assert_eq!(
            events.query(&[Filter::new().id(old.id())]).records,
            vec![old.clone()]
        );
        events.accept(record(&keys, 2, vec![]));
        assert!(changes.recv().unwrap().replaced.contains(&old.id()));
        backend.remove(&BTreeSet::from([old.id()])).unwrap();
        assert!(!backend.contains(&old.id()).unwrap());
        assert!(
            changes
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .removed
                .contains(&old.id())
        );
    }
}
