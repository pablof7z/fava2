//! A single configurable LRU of records and their supplied facts.
#![doc = include_str!("../README.md")]

use fava_event_model::{EventFacts, EventLookup, EventRecord, matches_filter, merge_record};
use fava_event_store::StoreBackend;
use lru::LruCache;
use nostr::prelude::{EventId, Filter};
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

struct Entry {
    record: Option<EventRecord>,
    facts: EventFacts,
}

/// Evicting an entry forgets both its body and its facts. There is no side store.
#[derive(Clone)]
pub struct MemoryStoreBackend {
    entries: Arc<Mutex<LruCache<EventId, Entry>>>,
}

impl MemoryStoreBackend {
    pub fn new(capacity: NonZeroUsize) -> Self {
        Self {
            entries: Arc::new(Mutex::new(LruCache::new(capacity))),
        }
    }
}

impl StoreBackend for MemoryStoreBackend {
    type Error = Infallible;
    fn write(&self, records: &[EventRecord], facts: &EventFacts) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        for record in records {
            if let Some(entry) = entries.get_mut(&record.id()) {
                if let Some(held) = &mut entry.record {
                    merge_record(held, record);
                } else {
                    entry.record = Some(record.clone());
                }
            } else {
                entries.put(
                    record.id(),
                    Entry {
                        record: Some(record.clone()),
                        facts: EventFacts::default(),
                    },
                );
            }
        }
        for (coordinate, event) in &facts.latest_versions {
            for (_, entry) in entries.iter_mut() {
                entry.facts.latest_versions.remove(coordinate);
            }
            if !entries.contains(&event.id) {
                entries.put(
                    event.id,
                    Entry {
                        record: None,
                        facts: EventFacts::default(),
                    },
                );
            }
            entries
                .get_mut(&event.id)
                .unwrap()
                .facts
                .latest_versions
                .insert(coordinate.clone(), Arc::clone(event));
        }
        for event in &facts.deletions {
            if !entries.contains(&event.id) {
                entries.put(
                    event.id,
                    Entry {
                        record: None,
                        facts: EventFacts::default(),
                    },
                );
            }
            let deletions = &mut entries.get_mut(&event.id).unwrap().facts.deletions;
            if !deletions.iter().any(|known| known.id == event.id) {
                deletions.push(Arc::clone(event));
            }
        }
        Ok(())
    }
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        let ids: Vec<_> = entries
            .iter()
            .filter_map(|(id, entry)| {
                entry
                    .record
                    .as_ref()
                    .filter(|record| {
                        filters
                            .iter()
                            .any(|filter| matches_filter(record.event(), filter))
                    })
                    .map(|_| *id)
            })
            .collect();
        Ok(ids
            .into_iter()
            .filter_map(|id| entries.get(&id).and_then(|entry| entry.record.clone()))
            .collect())
    }
    fn read_facts(&self, lookup: &EventLookup) -> Result<EventFacts, Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        let mut facts = EventFacts::default();
        for id in &lookup.ids {
            if let Some(record) = entries.get(id).and_then(|entry| entry.record.as_ref()) {
                facts.events.insert(*id, Arc::clone(record.event()));
                facts.relays.insert(*id, record.relays().clone());
            }
        }
        for (_, entry) in entries.iter() {
            facts
                .deletions
                .extend(entry.facts.deletions.iter().cloned());
            for (coordinate, event) in &entry.facts.latest_versions {
                if lookup.coordinates.contains(coordinate) {
                    facts
                        .latest_versions
                        .insert(coordinate.clone(), Arc::clone(event));
                }
            }
        }
        Ok(facts)
    }
    fn count(&self) -> Result<u64, Infallible> {
        Ok(self
            .entries
            .lock()
            .expect("memory cache lock poisoned")
            .iter()
            .filter(|(_, e)| e.record.is_some())
            .count() as u64)
    }
    fn contains(&self, id: &EventId) -> Result<bool, Infallible> {
        Ok(self
            .entries
            .lock()
            .expect("memory cache lock poisoned")
            .peek(id)
            .is_some_and(|entry| entry.record.is_some()))
    }
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        for id in ids {
            if let Some(entry) = entries.peek_mut(id) {
                entry.record = None;
            }
            if entries
                .peek(id)
                .is_some_and(|e| e.facts.latest_versions.is_empty() && e.facts.deletions.is_empty())
            {
                entries.pop(id);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};
    fn record(keys: &Keys, kind: Kind, at: u64) -> EventRecord {
        let event: Event = EventBuilder::new(kind, "x")
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    }

    #[test]
    fn single_lru_eviction_forgets_body_and_its_fact() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(1).unwrap());
        let winner = record(&Keys::generate(), Kind::Metadata, 1);
        let coordinate = winner.event().coordinate().unwrap();
        let mut facts = EventFacts::default();
        facts
            .latest_versions
            .insert(coordinate.clone(), Arc::clone(winner.event()));
        backend
            .write(std::slice::from_ref(&winner), &facts)
            .unwrap();
        backend.remove(&BTreeSet::from([winner.id()])).unwrap();
        assert_eq!(backend.count().unwrap(), 0);
        assert_eq!(
            backend
                .read_facts(&EventLookup {
                    coordinates: BTreeSet::from([coordinate.clone()]),
                    ..Default::default()
                })
                .unwrap()
                .latest_versions
                .len(),
            1
        );
        let ephemeral = record(&Keys::generate(), Kind::Custom(20001), 2);
        backend
            .write(std::slice::from_ref(&ephemeral), &EventFacts::default())
            .unwrap();
        assert_eq!(backend.read(&[Filter::new()]).unwrap(), vec![ephemeral]);
        assert!(
            backend
                .read_facts(&EventLookup {
                    coordinates: BTreeSet::from([coordinate]),
                    ..Default::default()
                })
                .unwrap()
                .latest_versions
                .is_empty()
        );
    }

    #[test]
    fn old_body_write_preserves_explicit_winner_without_independent_ranking() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(3).unwrap());
        let keys = Keys::generate();
        let old = record(&keys, Kind::Metadata, 1);
        let new = record(&keys, Kind::Metadata, 2);
        let coordinate = new.event().coordinate().unwrap();
        let mut facts = EventFacts::default();
        facts
            .latest_versions
            .insert(coordinate.clone(), Arc::clone(new.event()));
        backend.write(std::slice::from_ref(&new), &facts).unwrap();
        backend
            .write(std::slice::from_ref(&old), &EventFacts::default())
            .unwrap();
        assert!(backend.contains(&old.id()).unwrap());
        assert_eq!(
            backend
                .read_facts(&EventLookup {
                    coordinates: BTreeSet::from([coordinate.clone()]),
                    ..Default::default()
                })
                .unwrap()
                .latest_versions[&coordinate]
                .id,
            new.id()
        );
    }
}
