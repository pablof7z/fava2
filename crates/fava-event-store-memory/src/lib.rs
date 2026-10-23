//! One bounded LRU of records and supplied metadata, with direct key lookups.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventRecord, matches_filter, merge_record,
};
use fava_event_store::{CacheWrite, StoreBackend};
use lru::LruCache;
use nostr::prelude::{Coordinate, EventId, Filter, PublicKey};
use std::convert::Infallible;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Record(EventId),
    Coordinate(Coordinate),
    Deleted(EventId, PublicKey),
}
enum Entry {
    Record(EventRecord),
    Coordinate(CoordinateState),
    Deleted,
}

/// All retained events and metadata count against this one LRU's capacity.
#[derive(Clone)]
pub struct MemoryStoreBackend {
    entries: Arc<Mutex<LruCache<Key, Entry>>>,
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

    fn write(&self, update: &CacheWrite) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        for record in &update.records {
            match entries.get_mut(&Key::Record(record.id())) {
                Some(Entry::Record(held)) => merge_record(held, record),
                _ => {
                    entries.put(Key::Record(record.id()), Entry::Record(record.clone()));
                }
            }
        }
        for (coordinate, rank) in &update.latest {
            let key = Key::Coordinate(coordinate.clone());
            match entries.get_mut(&key) {
                Some(Entry::Coordinate(state)) => state.latest = *rank,
                _ => {
                    entries.put(
                        key,
                        Entry::Coordinate(CoordinateState {
                            latest: *rank,
                            ..Default::default()
                        }),
                    );
                }
            }
        }
        for target in &update.deletions {
            match target {
                DeletionTarget::Id { id, author } => {
                    entries.put(Key::Deleted(*id, *author), Entry::Deleted);
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    let key = Key::Coordinate(coordinate.clone());
                    match entries.get_mut(&key) {
                        Some(Entry::Coordinate(state)) => {
                            state.deleted_before =
                                Some(state.deleted_before.map_or(*before, |old| old.max(*before)))
                        }
                        _ => {
                            entries.put(
                                key,
                                Entry::Coordinate(CoordinateState {
                                    deleted_before: Some(*before),
                                    ..Default::default()
                                }),
                            );
                        }
                    }
                }
            }
        }
        for target in &update.unmarks {
            match target {
                DeletionTarget::Id { id, author } => {
                    entries.pop(&Key::Deleted(*id, *author));
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    if let Some(Entry::Coordinate(state)) =
                        entries.get_mut(&Key::Coordinate(coordinate.clone()))
                        && state.deleted_before == Some(*before)
                    {
                        state.deleted_before = None;
                    }
                }
            }
        }
        for id in &update.removed {
            entries.pop(&Key::Record(*id));
        }
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        if filters
            .iter()
            .all(|filter| filter.ids.as_ref().is_some_and(|ids| !ids.is_empty()))
        {
            let ids: std::collections::BTreeSet<_> = filters
                .iter()
                .flat_map(|filter| filter.ids.iter().flatten().copied())
                .collect();
            return Ok(ids
                .into_iter()
                .filter_map(|id| match entries.get(&Key::Record(id)) {
                    Some(Entry::Record(record))
                        if filters
                            .iter()
                            .any(|filter| matches_filter(record.event(), filter)) =>
                    {
                        Some(record.clone())
                    }
                    _ => None,
                })
                .collect());
        }
        let keys: Vec<_> = entries
            .iter()
            .filter_map(|(key, value)| match value {
                Entry::Record(record)
                    if filters
                        .iter()
                        .any(|filter| matches_filter(record.event(), filter)) =>
                {
                    Some(key.clone())
                }
                _ => None,
            })
            .collect();
        Ok(keys
            .into_iter()
            .filter_map(|key| match entries.get(&key) {
                Some(Entry::Record(record)) => Some(record.clone()),
                _ => None,
            })
            .collect())
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Infallible> {
        Ok(
            match self
                .entries
                .lock()
                .expect("memory cache lock poisoned")
                .get(&Key::Coordinate(coordinate.clone()))
            {
                Some(Entry::Coordinate(state)) => state.clone(),
                _ => CoordinateState::default(),
            },
        )
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Infallible> {
        Ok(self
            .entries
            .lock()
            .expect("memory cache lock poisoned")
            .get(&Key::Deleted(*id, *author))
            .is_some())
    }

    fn contains(&self, id: &EventId) -> Result<bool, Infallible> {
        Ok(self
            .entries
            .lock()
            .expect("memory cache lock poisoned")
            .contains(&Key::Record(*id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::{Event, EventRank};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};

    fn record(keys: &Keys, at: u64) -> EventRecord {
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    }

    #[test]
    fn supplied_rank_survives_old_event_write_and_event_removal() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let keys = Keys::generate();
        let old = record(&keys, 1);
        let new = record(&keys, 2);
        let coordinate = new.event().coordinate().unwrap();
        backend
            .write(&CacheWrite {
                records: vec![new.clone()],
                latest: [(coordinate.clone(), Some(EventRank::of(new.event())))].into(),
                ..Default::default()
            })
            .unwrap();
        backend
            .write(&CacheWrite {
                records: vec![old],
                removed: [new.id()].into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(new.event()))
        );
        assert!(!backend.contains(&new.id()).unwrap());
    }

    #[test]
    fn unmarks_clear_only_the_matching_marker_and_none_clears_the_pointer() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let keys = Keys::generate();
        let new = record(&keys, 2);
        let coordinate = new.event().coordinate().unwrap();
        let id = DeletionTarget::Id {
            id: new.id(),
            author: keys.public_key(),
        };
        let cutoff = |at| DeletionTarget::Coordinate {
            coordinate: coordinate.clone(),
            before: Timestamp::from_secs(at),
        };
        backend
            .write(&CacheWrite {
                latest: [(coordinate.clone(), Some(EventRank::of(new.event())))].into(),
                deletions: vec![id.clone(), cutoff(5)],
                ..Default::default()
            })
            .unwrap();
        backend
            .write(&CacheWrite {
                unmarks: vec![cutoff(4)],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().deleted_before,
            Some(Timestamp::from_secs(5))
        );
        backend
            .write(&CacheWrite {
                unmarks: vec![id, cutoff(5)],
                latest: [(coordinate.clone(), None)].into(),
                ..Default::default()
            })
            .unwrap();
        let state = backend.latest(&coordinate).unwrap();
        assert_eq!((state.latest, state.deleted_before), (None, None));
        assert!(!backend.is_deleted(&new.id(), &keys.public_key()).unwrap());
    }

    #[test]
    fn author_qualified_markers_share_the_single_eviction_budget() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(1).unwrap());
        let alice = Keys::generate();
        let bob = Keys::generate();
        let target = record(&alice, 1);
        backend
            .write(&CacheWrite {
                deletions: vec![DeletionTarget::Id {
                    id: target.id(),
                    author: alice.public_key(),
                }],
                ..Default::default()
            })
            .unwrap();
        assert!(
            backend
                .is_deleted(&target.id(), &alice.public_key())
                .unwrap()
        );
        assert!(!backend.is_deleted(&target.id(), &bob.public_key()).unwrap());
        backend
            .write(&CacheWrite {
                records: vec![target.clone()],
                ..Default::default()
            })
            .unwrap();
        assert!(
            !backend
                .is_deleted(&target.id(), &alice.public_key())
                .unwrap()
        );
    }
}
