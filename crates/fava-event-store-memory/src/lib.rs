//! One bounded LRU of records and supplied metadata, with direct key lookups.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays, deletion_targets,
    merge, pointer,
};
use fava_event_store::StoreBackend;
use fava_primitives::{Event, matches_filter};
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
    Record(EventWithRelays),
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

    fn write(&self, change: &EventChange) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        if let Some(incoming) = &change.event {
            match entries.get_mut(&Key::Record(incoming.id())) {
                Some(Entry::Record(held)) => merge(held, incoming),
                _ => {
                    entries.put(Key::Record(incoming.id()), Entry::Record(incoming.clone()));
                }
            }
        }
        if let Some((coordinate, rank)) = pointer(change) {
            let key = Key::Coordinate(coordinate);
            match entries.get_mut(&key) {
                Some(Entry::Coordinate(state)) => state.latest = Some(rank),
                _ => {
                    entries.put(
                        key,
                        Entry::Coordinate(CoordinateState {
                            latest: Some(rank),
                            ..Default::default()
                        }),
                    );
                }
            }
        }
        for target in change.event.iter().flat_map(|e| deletion_targets(&e.event)) {
            match target {
                DeletionTarget::Id { id, author } => {
                    entries.put(Key::Deleted(id, author), Entry::Deleted);
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    let key = Key::Coordinate(coordinate);
                    match entries.get_mut(&key) {
                        Some(Entry::Coordinate(state)) => {
                            state.deleted_before =
                                Some(state.deleted_before.map_or(before, |old| old.max(before)))
                        }
                        _ => {
                            entries.put(
                                key,
                                Entry::Coordinate(CoordinateState {
                                    deleted_before: Some(before),
                                    ..Default::default()
                                }),
                            );
                        }
                    }
                }
            }
        }
        for id in &change.deletes {
            entries.pop(&Key::Record(*id));
        }
        Ok(())
    }

    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        entries.pop(&Key::Record(stopped.id));
        if let Some(coordinate) = stopped.coordinate()
            && let Some(Entry::Coordinate(state)) = entries.get_mut(&Key::Coordinate(coordinate))
            && state.latest.is_some_and(|rank| rank.id == stopped.id)
        {
            state.latest = restored.map(|restored| EventRank::of(&restored.event));
        }
        for target in deletion_targets(stopped) {
            match target {
                DeletionTarget::Id { id, author } => {
                    entries.pop(&Key::Deleted(id, author));
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    if let Some(Entry::Coordinate(state)) =
                        entries.get_mut(&Key::Coordinate(coordinate))
                        && state.deleted_before == Some(before)
                    {
                        state.deleted_before = None;
                    }
                }
            }
        }
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventWithRelays>, Infallible> {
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
                            .any(|filter| matches_filter(&record.event, filter)) =>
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
                        .any(|filter| matches_filter(&record.event, filter)) =>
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
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

    fn event(keys: &Keys, at: u64) -> EventWithRelays {
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        }
    }

    fn deletion(keys: &Keys, at: u64, tags: Vec<Tag>) -> EventWithRelays {
        let event: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        }
    }

    fn change(event: &EventWithRelays) -> EventChange {
        EventChange {
            event: Some(event.clone()),
            ..Default::default()
        }
    }

    #[test]
    fn supplied_rank_survives_old_event_write_and_event_removal() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let keys = Keys::generate();
        let old = event(&keys, 1);
        let new = event(&keys, 2);
        let coordinate = new.event.coordinate().unwrap();
        backend.write(&change(&new)).unwrap();
        backend
            .write(&EventChange {
                event: Some(old),
                superseded: true,
                deletes: vec![new.id()],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
        assert!(!backend.contains(&new.id()).unwrap());
    }

    #[test]
    fn stopping_clears_only_the_matching_marker_and_none_clears_the_pointer() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let keys = Keys::generate();
        let new = event(&keys, 2);
        let coordinate = new.event.coordinate().unwrap();
        let cutoff = |at| {
            deletion(
                &keys,
                at,
                vec![
                    Tag::event(new.id()),
                    Tag::coordinate(coordinate.clone(), None),
                ],
            )
        };
        backend.write(&change(&new)).unwrap();
        let five = cutoff(5);
        backend.write(&change(&five)).unwrap();
        assert!(backend.is_deleted(&new.id(), &keys.public_key()).unwrap());
        backend.stop(&cutoff(4).event, None).unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().deleted_before,
            Some(Timestamp::from_secs(5))
        );
        backend.stop(&five.event, None).unwrap();
        assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
        assert!(!backend.is_deleted(&new.id(), &keys.public_key()).unwrap());
        backend.stop(&new.event, None).unwrap();
        assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
        assert!(!backend.contains(&new.id()).unwrap());
    }

    #[test]
    fn stopping_restores_the_pointer_only_when_it_names_the_stopped_event() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let keys = Keys::generate();
        let old = event(&keys, 1);
        let new = event(&keys, 2);
        let coordinate = new.event.coordinate().unwrap();
        backend.write(&change(&old)).unwrap();
        backend.write(&change(&new)).unwrap();
        backend.stop(&old.event, Some(&old)).unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
        backend.stop(&new.event, Some(&old)).unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&old.event))
        );
    }

    #[test]
    fn author_qualified_markers_share_the_single_eviction_budget() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(1).unwrap());
        let alice = Keys::generate();
        let bob = Keys::generate();
        let target = event(&alice, 1);
        backend
            .write(&change(&deletion(&alice, 2, vec![Tag::event(target.id())])))
            .unwrap();
        assert!(
            backend
                .is_deleted(&target.id(), &alice.public_key())
                .unwrap()
        );
        assert!(!backend.is_deleted(&target.id(), &bob.public_key()).unwrap());
        backend.write(&change(&target)).unwrap();
        assert!(
            !backend
                .is_deleted(&target.id(), &alice.public_key())
                .unwrap()
        );
    }
}
