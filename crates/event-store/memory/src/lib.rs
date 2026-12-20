//! One bounded LRU of records and supplied metadata, with direct key lookups.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventWithRelays, expired, merge, pointer,
};
use fava_event_store::StoreBackend;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, PublicKey, Timestamp, matches_filter,
};
use lru::LruCache;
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

    pub fn unbounded() -> Self {
        Self {
            entries: Arc::new(Mutex::new(LruCache::unbounded())),
        }
    }
}

impl StoreBackend for MemoryStoreBackend {
    type Error = Infallible;

    fn write(&self, changes: &[EventChange]) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        for change in changes {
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
            for target in &change.mark_deleted {
                match target {
                    DeletionTarget::Id { id, author } => {
                        entries.put(Key::Deleted(*id, *author), Entry::Deleted);
                    }
                    DeletionTarget::Coordinate { coordinate, before } => {
                        let key = Key::Coordinate(coordinate.clone());
                        match entries.get_mut(&key) {
                            Some(Entry::Coordinate(state)) => {
                                state.deleted_before = Some(
                                    state.deleted_before.map_or(*before, |old| old.max(*before)),
                                )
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
            for id in change.deletes.iter().chain(&change.replaces) {
                entries.pop(&Key::Record(*id));
            }
        }
        Ok(())
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        entries.pop(&Key::Record(stopped.id));
        if let Some(coordinate) = stopped.coordinate()
            && let Some(Entry::Coordinate(state)) = entries.get_mut(&Key::Coordinate(coordinate))
            && state.latest.is_some_and(|rank| rank.id == stopped.id)
        {
            state.latest = None;
        }
        for target in unmark {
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
        Ok(())
    }

    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Infallible> {
        let mut entries = self.entries.lock().expect("memory cache lock poisoned");
        let now = Timestamp::now();
        let mut found = std::collections::BTreeMap::new();
        for filter in filters {
            if filter.matches_nothing() {
                continue;
            }
            let mut matching: Vec<EventWithRelays> = match &filter.ids {
                Some(ids) => ids
                    .iter()
                    .filter_map(|id| match entries.peek(&Key::Record(*id)) {
                        Some(Entry::Record(record)) => Some(record.clone()),
                        _ => None,
                    })
                    .filter(|record| {
                        !expired(&record.event, now) && matches_filter(&record.event, filter)
                    })
                    .collect(),
                None => entries
                    .iter()
                    .filter_map(|(_, value)| match value {
                        Entry::Record(record)
                            if !expired(&record.event, now)
                                && matches_filter(&record.event, filter) =>
                        {
                            Some(record.clone())
                        }
                        _ => None,
                    })
                    .collect(),
            };
            matching.sort_by(|left, right| {
                right
                    .event
                    .created_at
                    .cmp(&left.event.created_at)
                    .then_with(|| left.id().cmp(&right.id()))
            });
            matching.truncate(filter.limit.unwrap_or(usize::MAX));
            for record in matching {
                // Reading a record keeps it from eviction.
                entries.promote(&Key::Record(record.id()));
                found.entry(record.id()).or_insert(record);
            }
        }
        Ok(found.into_values().collect())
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

    /// Counts the record entries: coordinate records and deletion markers share the LRU but are
    /// not events. Counting does not refresh any entry.
    fn count(&self) -> Result<u64, Infallible> {
        Ok(self
            .entries
            .lock()
            .expect("memory cache lock poisoned")
            .iter()
            .filter(|(_, entry)| matches!(entry, Entry::Record(_)))
            .count() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_event_model::EventRank;
    use fava_primitives::{KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE, Tag};
    use fava_test_support::TestAccount;

    async fn event(account: &TestAccount, at: u64) -> EventWithRelays {
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_METADATA)
                    .set_content("profile")
                    .created_at(Timestamp::from_secs(at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        }
    }

    async fn deletion(account: &TestAccount, at: u64, tags: Vec<Tag>) -> EventWithRelays {
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_EVENT_DELETION)
                    .add_tags(tags)
                    .created_at(Timestamp::from_secs(at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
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

    #[tokio::test]
    async fn count_is_the_stored_events_without_coordinates_or_markers() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(16).unwrap());
        let author = TestAccount::new("author");
        assert_eq!(backend.count().unwrap(), 0);
        let old = event(&author, 1).await;
        let new = event(&author, 2).await;
        backend.write(&[change(&old)]).unwrap();
        backend.write(&[change(&new)]).unwrap();
        // Both versions of the replaceable event count; the coordinate record does not.
        assert_eq!(backend.count().unwrap(), 2);
        let marker = deletion(&author, 3, vec![Tag::event(old.id())]).await;
        backend
            .write(&[EventChange {
                event: Some(marker),
                deletes: vec![old.id()],
                mark_deleted: vec![DeletionTarget::Id {
                    id: old.id(),
                    author: author.public_key(),
                }],
                ..Default::default()
            }])
            .unwrap();
        // The deletion event is an event; its marker and the removed event are not counted.
        assert_eq!(backend.count().unwrap(), 2);
    }

    #[tokio::test]
    async fn read_returns_the_newest_matches_per_filter() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(16).unwrap());
        let author = TestAccount::new("author");
        let mut ids = Vec::new();
        for at in 1..=5 {
            let record = event(&author, at).await;
            ids.push(record.id());
            backend.write(&[change(&record)]).unwrap();
        }
        let read = |filters: &[FilterSnapshot]| {
            let mut found: Vec<_> = backend
                .read(filters)
                .unwrap()
                .iter()
                .map(EventWithRelays::id)
                .collect();
            found.sort();
            found
        };
        let mut newest = ids[3..].to_vec();
        newest.sort();
        assert_eq!(read(&[FilterSnapshot::new().limit(2)]), newest);
        assert_eq!(read(&[FilterSnapshot::new().limit(0)]), Vec::new());
        assert_eq!(read(&[FilterSnapshot::new()]).len(), 5);
        let mut union = vec![ids[0], ids[4]];
        union.sort();
        assert_eq!(
            read(&[
                FilterSnapshot::new().limit(1),
                FilterSnapshot::new().id(ids[0])
            ]),
            union
        );
    }

    #[tokio::test]
    async fn supplied_rank_survives_old_event_write_and_event_removal() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let author = TestAccount::new("author");
        let old = event(&author, 1).await;
        let new = event(&author, 2).await;
        let coordinate = new.event.coordinate().unwrap();
        backend.write(&[change(&new)]).unwrap();
        backend
            .write(&[EventChange {
                event: Some(old),
                superseded: true,
                deletes: vec![new.id()],
                ..Default::default()
            }])
            .unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(new.id())])
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn stopping_clears_only_the_matching_marker_and_none_clears_the_pointer() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let author = TestAccount::new("author");
        let new = event(&author, 2).await;
        let coordinate = new.event.coordinate().unwrap();
        let deletion_at = async |at| {
            deletion(
                &author,
                at,
                vec![Tag::event(new.id()), Tag::coordinate(&coordinate, None)],
            )
            .await
        };
        let markers_at = |at| {
            vec![
                DeletionTarget::Id {
                    id: new.id(),
                    author: author.public_key(),
                },
                DeletionTarget::Coordinate {
                    coordinate: coordinate.clone(),
                    before: Timestamp::from_secs(at),
                },
            ]
        };
        backend.write(&[change(&new)]).unwrap();
        let four = deletion_at(4).await;
        let five = deletion_at(5).await;
        backend.write(&[change(&five)]).unwrap();
        assert!(!backend.is_deleted(&new.id(), &author.public_key()).unwrap());
        assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
        for (event, at) in [(&five, 5), (&four, 4)] {
            backend
                .write(&[EventChange {
                    mark_deleted: markers_at(at),
                    ..change(event)
                }])
                .unwrap();
        }
        assert!(backend.is_deleted(&new.id(), &author.public_key()).unwrap());
        backend.stop(&four.event, &markers_at(4)).unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().deleted_before,
            Some(Timestamp::from_secs(5))
        );
        // The explicit ID marker is shared by both deletion events.
        assert!(!backend.is_deleted(&new.id(), &author.public_key()).unwrap());
        backend.stop(&five.event, &markers_at(5)).unwrap();
        assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
        backend.stop(&new.event, &[]).unwrap();
        assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(new.id())])
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn stopping_clears_the_pointer_only_when_it_names_the_stopped_event() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(8).unwrap());
        let author = TestAccount::new("author");
        let old = event(&author, 1).await;
        let new = event(&author, 2).await;
        let coordinate = new.event.coordinate().unwrap();
        backend.write(&[change(&old)]).unwrap();
        backend.write(&[change(&new)]).unwrap();
        backend.stop(&old.event, &[]).unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
        backend.stop(&new.event, &[]).unwrap();
        assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
    }

    #[tokio::test]
    async fn unbounded_retains_all_written_events_without_eviction() {
        let backend = MemoryStoreBackend::unbounded();
        let author = TestAccount::new("author");
        let mut ids = Vec::new();
        for at in 1..=64 {
            let record = EventWithRelays {
                event: Arc::new(
                    author
                        .sign(
                            EventBuilder::new()
                                .kind(KIND_TEXT_NOTE)
                                .set_content(format!("note-{at}"))
                                .created_at(Timestamp::from_secs(at))
                                .finalize(author.public_key())
                                .unwrap(),
                        )
                        .await,
                ),
                relays: Default::default(),
            };
            ids.push(record.id());
            backend.write(&[change(&record)]).unwrap();
        }
        assert_eq!(backend.count().unwrap(), 64);
        assert_eq!(backend.read(&[FilterSnapshot::new()]).unwrap().len(), 64);
        assert_eq!(
            backend
                .read(&[FilterSnapshot::new().id(ids[0])])
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn replacing_an_event_hard_deletes_the_replaced_record() {
        let backend = MemoryStoreBackend::unbounded();
        let author = TestAccount::new("author");
        let old = event(&author, 1).await;
        let new = event(&author, 2).await;
        let coordinate = old.event.coordinate().unwrap();
        backend.write(&[change(&old)]).unwrap();
        backend
            .write(&[EventChange {
                event: Some(new.clone()),
                replaces: vec![old.id()],
                ..Default::default()
            }])
            .unwrap();
        assert_eq!(backend.count().unwrap(), 1);
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(old.id())])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            backend.read(&[FilterSnapshot::new().id(new.id())]).unwrap(),
            vec![new.clone()]
        );
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
    }

    #[tokio::test]
    async fn expired_events_are_filtered_before_truncate() {
        let backend = MemoryStoreBackend::unbounded();
        let author = TestAccount::new("author");
        let make = async |at: u64, tags: Vec<Tag>| EventWithRelays {
            event: Arc::new(
                author
                    .sign(
                        EventBuilder::new()
                            .kind(KIND_TEXT_NOTE)
                            .set_content(format!("note-{at}"))
                            .created_at(Timestamp::from_secs(at))
                            .add_tags(tags)
                            .finalize(author.public_key())
                            .unwrap(),
                    )
                    .await,
            ),
            relays: Default::default(),
        };
        let expired_newest = make(50, vec![Tag::expiration(Timestamp::from_secs(1))]).await;
        let expired_second = make(40, vec![Tag::expiration(Timestamp::from_secs(2))]).await;
        let live_future = make(30, vec![Tag::expiration(Timestamp::from_secs(u64::MAX))]).await;
        let live_plain = make(20, vec![]).await;
        let live_oldest = make(10, vec![]).await;
        for record in [
            &expired_newest,
            &expired_second,
            &live_future,
            &live_plain,
            &live_oldest,
        ] {
            backend.write(&[change(record)]).unwrap();
        }

        let mut got: Vec<_> = backend
            .read(&[FilterSnapshot::new().limit(2)])
            .unwrap()
            .into_iter()
            .map(|r| r.id())
            .collect();
        got.sort();
        let mut expected = vec![live_future.id(), live_plain.id()];
        expected.sort();
        assert_eq!(got, expected);
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(expired_newest.id())])
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn author_qualified_markers_share_the_single_eviction_budget() {
        let backend = MemoryStoreBackend::new(NonZeroUsize::new(1).unwrap());
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let target = event(&alice, 1).await;
        backend
            .write(&[EventChange {
                mark_deleted: vec![DeletionTarget::Id {
                    id: target.id(),
                    author: alice.public_key(),
                }],
                ..change(&deletion(&alice, 2, vec![Tag::event(target.id())]).await)
            }])
            .unwrap();
        assert!(
            backend
                .is_deleted(&target.id(), &alice.public_key())
                .unwrap()
        );
        assert!(!backend.is_deleted(&target.id(), &bob.public_key()).unwrap());
        backend.write(&[change(&target)]).unwrap();
        assert!(
            !backend
                .is_deleted(&target.id(), &alice.public_key())
                .unwrap()
        );
    }
}
