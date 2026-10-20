//! Shared event facts and synchronous producer input.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    EventChange, EventChangeCallback, EventFacts, EventLookup, EventRecord, deletes, expired,
    merge_record, supersedes,
};
use fava_event_store::{CacheRead, CacheWrite, EventCache, merge_facts};
use nostr::prelude::{EventId, Filter, Kind, Timestamp};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

/// The one place that decides, for the whole process, which body is current for a
/// coordinate, what a NIP-09 deletion removes and when a NIP-40 expiration takes a
/// record out of every view. `Events` is cheap to `Clone`: every clone shares the
/// same cache, output callback and background expiry thread.
#[derive(Clone)]
pub struct Events {
    inner: Arc<Inner>,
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

impl Events {
    /// Creates `Events` over a required cache and a required output callback, both
    /// fixed for the life of this instance, and starts its background expiry thread.
    pub fn new(cache: Arc<dyn EventCache>, on_change: EventChangeCallback) -> Self {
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
        Self { inner }
    }

    /// Merges full records and announces relationships. Storage is made readable
    /// before notifying readers, and no fava-events lock spans the external callback.
    pub fn accept(&self, mut record: EventRecord) {
        let change = {
            let _change = self
                .inner
                .changes
                .lock()
                .expect("event changes lock poisoned");
            let event = record.event();
            let mut lookup = EventLookup {
                ids: BTreeSet::from([record.id()]),
                coordinates: event.coordinate().into_iter().collect(),
            };
            if event.kind == Kind::EventDeletion {
                lookup.ids.extend(event.tags.event_ids());
                lookup.coordinates.extend(event.tags.coordinates());
            }
            let known = self.inner.cache.read_facts(&lookup);
            let previous = known.events.get(&record.id()).map(|event| {
                EventRecord::new(
                    Arc::clone(event),
                    known.relays.get(&record.id()).cloned().unwrap_or_default(),
                )
            });
            if let Some(previous) = &previous {
                merge_record(&mut record, previous);
            }

            let mut facts = EventFacts::default();
            let mut superseded = BTreeSet::new();
            if let Some(coordinate) = record.event().coordinate() {
                let latest = match known.latest_versions.get(&coordinate) {
                    Some(latest) if supersedes(latest, record.event()) => {
                        superseded.insert(record.id());
                        Arc::clone(latest)
                    }
                    Some(latest) if supersedes(record.event(), latest) => {
                        superseded.insert(latest.id);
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
                        self.inner
                            .cache
                            .read(&[filter])
                            .records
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
            if previous.as_ref() == Some(&record) && removed.is_empty() {
                return;
            }
            self.schedule(std::slice::from_ref(&record));
            self.inner.cache.write(CacheWrite {
                records: vec![record.clone()],
                facts,
                removed: removed.clone(),
            });
            // Even an expired deletion/replacement carries causal facts. The
            // removed set controls visibility; the record still targets held views.
            EventChange {
                record: Some(record),
                superseded,
                removed,
            }
        };
        (self.inner.output)(change);
    }

    /// Delegates matching to the two known sources. fava-observations owns final
    /// admission, replacement selection, order and limits.
    pub fn seed(
        &self,
        filters: &[Filter],
        pending: &dyn Fn(&[Filter]) -> Vec<EventRecord>,
    ) -> CacheRead {
        let mut seed = self.inner.cache.read(filters);
        let pending = pending(filters);
        let lookup = EventLookup {
            ids: pending.iter().map(EventRecord::id).collect(),
            coordinates: pending
                .iter()
                .filter_map(|r| r.event().coordinate())
                .collect(),
        };
        merge_facts(&mut seed.facts, &self.inner.cache.read_facts(&lookup));
        for record in &pending {
            if let Some(coordinate) = record.event().coordinate() {
                let mut facts = EventFacts::default();
                facts
                    .latest_versions
                    .insert(coordinate, Arc::clone(record.event()));
                merge_facts(&mut seed.facts, &facts);
            }
            if record.event().kind == Kind::EventDeletion {
                let mut facts = EventFacts::default();
                facts.deletions.push(Arc::clone(record.event()));
                merge_facts(&mut seed.facts, &facts);
            }
        }
        seed.records.extend(pending);
        self.schedule(&seed.records);
        seed
    }

    fn schedule(&self, records: &[EventRecord]) {
        let mut deadlines = self
            .inner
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
        self.inner.expiry.changed.notify_one();
    }

    fn expire(&self) {
        let removed = {
            let _change = self
                .inner
                .changes
                .lock()
                .expect("event changes lock poisoned");
            let now = Timestamp::now();
            let mut deadlines = self
                .inner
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
                self.inner.cache.write(CacheWrite {
                    removed: removed.clone(),
                    ..Default::default()
                });
            }
            removed
        };
        if !removed.is_empty() {
            (self.inner.output)(EventChange {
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
                    Events { inner }.expire();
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
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, RelayUrl, Tag};
    use std::sync::mpsc;
    fn record(keys: &Keys, at: u64, tags: Vec<Tag>) -> EventRecord {
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    }
    fn owner(backend: SqliteStoreBackend) -> (Events, mpsc::Receiver<EventChange>) {
        let cache = Arc::new(EventStore::new(backend));
        let (sender, receiver) = mpsc::channel();
        (
            Events::new(
                cache,
                Arc::new(move |change| {
                    sender.send(change).unwrap();
                }),
            ),
            receiver,
        )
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
        assert_eq!(
            changes.recv().unwrap().superseded,
            BTreeSet::from([old.id()])
        );
        let seed = events.seed(&[Filter::new().id(old.id())], &|_| vec![]);
        assert_eq!(seed.records, vec![old]);
        assert_eq!(seed.facts.latest_versions[&coordinate].id, new.id());
    }

    #[test]
    fn same_id_merges_signature_and_observed_relay_before_notifying() {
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
        assert_eq!(changes.recv().unwrap().record, Some(confirmed.clone()));
        events.accept(unsigned);
        let seed = events.seed(&[Filter::new()], &|_| vec![]);
        assert_eq!(seed.records, vec![confirmed]);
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
        assert_eq!(changes.recv().unwrap().record, Some(record.clone()));
        let expired = changes.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(expired.removed, BTreeSet::from([record.id()]));
        assert!(
            events
                .seed(&[Filter::new().id(record.id())], &|_| vec![])
                .records
                .is_empty()
        );
    }

    #[test]
    fn unfinished_publications_seed_without_an_events_matching_store() {
        let (events, _changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let record = record(&Keys::generate(), 1, vec![]);
        let seed = events.seed(&[Filter::new()], &|_| vec![record.clone()]);
        assert_eq!(seed.records, vec![record]);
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
    fn ephemeral_event_is_delivered_live_but_never_reaches_the_cache() {
        let (events, changes) = owner(SqliteStoreBackend::open(":memory:").unwrap());
        let ephemeral: Event = EventBuilder::new(Kind::Custom(20001), "ephemeral")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let record = EventRecord::new(Arc::new(ephemeral), Default::default());
        events.accept(record.clone());
        assert_eq!(changes.recv().unwrap().record, Some(record.clone()));
        // Reads through the cache's own synchronous path (which overlays anything still
        // unflushed), not the backend directly, so this does not race the writer thread.
        assert!(
            events
                .seed(&[Filter::new().id(record.id())], &|_| vec![])
                .records
                .is_empty()
        );
    }

    #[test]
    fn superseded_seed_keeps_its_expiry_deadline_after_backend_eviction() {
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
            events
                .seed(&[Filter::new().id(old.id())], &|_| vec![])
                .records,
            vec![old.clone()]
        );
        events.accept(record(&keys, 2, vec![]));
        assert!(changes.recv().unwrap().superseded.contains(&old.id()));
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
